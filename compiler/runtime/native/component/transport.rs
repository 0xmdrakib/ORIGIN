//! Independent component mailbox/profile; the0.30 script mailbox is unchanged.
use super::*;
#[cfg(feature = "native-host")]
use std::io::Write;
use std::sync::Mutex;

fn failure(
    status: &'static str,
    stage: &'static str,
    kind: &'static str,
    message: &str,
) -> (u32, Vec<u8>) {
    let bridge = Bridge::default();
    let mut envelope = Envelope::empty(&bridge);
    envelope.status = status;
    envelope.stage = stage;
    envelope.error = Some(ProtocolError { kind, message });
    encode(&envelope, if status == "invalid_request" { 2 } else { 3 })
}
/// Execute only a compiler-created fixed role. No caller-supplied values, types,
/// IDs, host grants or serialized manifest can construct executable authority.
pub fn invoke(bundle: &'static Bundle, bytes: Vec<u8>) -> (u32, Vec<u8>) {
    crate::runtime::with_stack(move || {
        let admitted = request(bundle, &bytes);
        // Decoding owns every admitted value. Release the raw request before
        // any execution clock import, Core allocation or source function call.
        drop(bytes);
        match admitted {
            Ok((request, export)) => execute(bundle, request, export),
            Err(error) => failure("invalid_request", "admission", "admission", &error.0),
        }
    })
    .unwrap_or_else(|_| {
        failure(
            "backend_error",
            "admission",
            "runtime_stack",
            "cannot allocate the runtime worker stack",
        )
    })
}
pub(super) fn encode(value: &impl Serialize, status: u32) -> (u32, Vec<u8>) {
    let mut output = crate::wasm::mailbox::Bounded {
        bytes: Vec::new(),
        limit: crate::wasm::RESPONSE_BYTES,
    };
    let result = crate::wasm::mailbox::Decimal(value)
        .serialize(&mut serde_json::Serializer::new(&mut output));
    // A failure to publish a complete report is a transport failure, with no
    // invented Core/cleanup observations. Hosts must not adopt any candidate.
    if result.is_err() {
        (3, Vec::new())
    } else {
        (status, output.bytes)
    }
}
enum State {
    Fresh,
    Input(Vec<u8>),
    Running,
    Done(Vec<u8>),
}
pub struct Mailbox {
    state: Mutex<State>,
}
impl Default for Mailbox {
    fn default() -> Self {
        Self::new()
    }
}
impl Mailbox {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State::Fresh),
        }
    }
    pub fn request_begin(&self, length: u32) -> u32 {
        if u64::from(length) > crate::virtual_io::REQUEST_BYTES as u64 {
            return 3;
        }
        let Ok(mut state) = self.state.try_lock() else {
            return 3;
        };
        if !matches!(*state, State::Fresh) {
            return 3;
        }
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(length as usize).is_err() {
            return 3;
        }
        bytes.resize(length as usize, 0);
        *state = State::Input(bytes);
        0
    }
    pub fn request_ptr(&self) -> u32 {
        let Ok(state) = self.state.try_lock() else {
            return 0;
        };
        match &*state {
            State::Input(bytes) if !bytes.is_empty() => bytes.as_ptr() as usize as u32,
            _ => 0,
        }
    }
    pub fn run(&self, bundle: &'static Bundle) -> u32 {
        let request = {
            let Ok(mut state) = self.state.try_lock() else {
                return 3;
            };
            if !matches!(*state, State::Input(_)) {
                return 3;
            }
            let State::Input(bytes) = std::mem::replace(&mut *state, State::Running) else {
                unreachable!()
            };
            bytes
        };
        // No lock or borrowed guest input survives imports or function calls.
        let (status, response) = invoke(bundle, request);
        let Ok(mut state) = self.state.try_lock() else {
            return 3;
        };
        *state = State::Done(response);
        status
    }
    pub fn response_ptr(&self) -> u32 {
        let Ok(state) = self.state.try_lock() else {
            return 0;
        };
        match &*state {
            State::Done(bytes) if !bytes.is_empty() => bytes.as_ptr() as usize as u32,
            _ => 0,
        }
    }
    pub fn response_len(&self) -> u32 {
        let Ok(state) = self.state.try_lock() else {
            return 0;
        };
        match &*state {
            State::Done(bytes) => bytes.len() as u32,
            _ => 0,
        }
    }
}

#[cfg(feature = "native-host")]
fn load(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let mut file = options.open(path)?;
    let before = file.metadata()?;
    let limit = crate::virtual_io::REQUEST_BYTES;
    if !before.is_file() || before.len() > limit as u64 {
        return Err(std::io::Error::other(
            "component invoke must be a bounded regular file",
        ));
    }
    let mut bytes = Vec::new();
    (&mut file).take(limit as u64 + 1).read_to_end(&mut bytes)?;
    let after = file.metadata()?;
    if bytes.len() > limit
        || bytes.len() as u64 != before.len()
        || before.len() != after.len()
        || before.modified()? != after.modified()?
    {
        return Err(std::io::Error::other(
            "component invoke file changed during admission",
        ));
    }
    Ok(bytes)
}
#[cfg(feature = "native-host")]
pub fn driver(bundle: &'static Bundle) -> i32 {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("usage: component-executable --invoke REQUEST.json");
        return 0;
    }
    if args.len() != 2 || args[0] != "--invoke" {
        eprintln!("usage: component-executable --invoke REQUEST.json");
        return 2;
    }
    let (status, bytes) = match load(std::path::Path::new(&args[1])) {
        Ok(bytes) => invoke(bundle, bytes),
        Err(error) => failure(
            "invalid_request",
            "admission",
            "admission",
            &error.to_string().chars().take(512).collect::<String>(),
        ),
    };
    let mut stdout = std::io::stdout().lock();
    if stdout
        .write_all(&bytes)
        .and_then(|_| stdout.write_all(b"\n"))
        .is_err()
    {
        return 3;
    }
    status as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shot_mailbox_preserves_accepted_input_and_final_response() {
        let mailbox = Mailbox::new();
        assert_eq!(mailbox.run(&super::super::tests::BUNDLE), 3);
        assert_eq!(
            mailbox.request_begin(crate::virtual_io::REQUEST_BYTES as u32 + 1),
            3
        );
        let request = super::super::tests::packet("\"42\"");
        assert_eq!(mailbox.request_begin(request.len() as u32), 0);
        {
            let mut state = mailbox.state.lock().unwrap();
            let State::Input(bytes) = &mut *state else {
                panic!()
            };
            bytes.copy_from_slice(&request);
        }
        assert_eq!(mailbox.request_begin(0), 3);
        {
            let state = mailbox.state.lock().unwrap();
            assert_eq!(mailbox.request_ptr(), 0);
            assert_eq!(mailbox.run(&super::super::tests::BUNDLE), 3);
            drop(state);
        }
        assert_eq!(mailbox.run(&super::super::tests::BUNDLE), 0);
        let before = {
            let state = mailbox.state.lock().unwrap();
            let State::Done(bytes) = &*state else {
                panic!()
            };
            bytes.clone()
        };
        assert_eq!(mailbox.request_begin(1), 3);
        assert_eq!(mailbox.run(&super::super::tests::BUNDLE), 3);
        let state = mailbox.state.lock().unwrap();
        let State::Done(bytes) = &*state else {
            panic!()
        };
        assert_eq!(bytes, &before);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["value"],
            "42"
        );
    }
}
