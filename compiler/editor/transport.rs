use std::io::{self, BufRead, Read, Write};

pub const MESSAGE_LIMIT: usize = 8 * 1_048_576;
const HEADER_LIMIT: usize = 8192;
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Bad framing is terminal: guessing a next frame could interpret body bytes as
/// headers. Malformed JSON within a complete frame is handled by the session.
pub fn read_frame(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut length = None;
    let mut total = 0;
    loop {
        let mut line = Vec::new();
        let read = input
            .by_ref()
            .take((HEADER_LIMIT + 1 - total) as u64)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return if total == 0 {
                Ok(None)
            } else {
                Err(invalid("truncated LSP header"))
            };
        }
        total += read;
        if total > HEADER_LIMIT || !line.ends_with(b"\r\n") || !line.is_ascii() {
            return Err(invalid("invalid or oversized LSP header"));
        }
        if line == b"\r\n" {
            break;
        }
        let text = std::str::from_utf8(&line[..line.len() - 2]).expect("ASCII header");
        let (name, value) = text
            .split_once(':')
            .ok_or_else(|| invalid("invalid LSP header field"))?;
        if name.eq_ignore_ascii_case("Content-Length") {
            if length.is_some() {
                return Err(invalid("duplicate Content-Length"));
            }
            let value = value.trim();
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("invalid Content-Length"));
            }
            let value: usize = value
                .parse()
                .map_err(|_| invalid("invalid Content-Length"))?;
            if value > MESSAGE_LIMIT {
                return Err(invalid("LSP message exceeds 8 MiB"));
            }
            length = Some(value);
        } else if name.eq_ignore_ascii_case("Content-Type") {
            for part in value.split(';').skip(1) {
                if let Some((name, value)) = part.trim().split_once('=')
                    && name.eq_ignore_ascii_case("charset")
                    && !value.eq_ignore_ascii_case("utf-8")
                    && !value.eq_ignore_ascii_case("utf8")
                {
                    return Err(invalid("only UTF-8 LSP content is supported"));
                }
            }
        }
    }
    let mut body = vec![0; length.ok_or_else(|| invalid("missing Content-Length"))?];
    input.read_exact(&mut body)?;
    Ok(Some(body))
}

pub fn write_frame(output: &mut impl Write, message: &serde_json::Value) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    write!(output, "Content-Length: {}\r\n\r\n", body.len())?;
    output.write_all(&body)?;
    output.flush()
}
