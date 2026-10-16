//! Bounded, data-only configuration for the experimental in-memory IO host.
//! This never accepts source, IR, function IDs, or native filesystem grants.
use crate::host_io::{IoHost, IoLimits, IoPolicy, MemoryLimits, MemoryVolume};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{collections::BTreeSet, fmt, marker::PhantomData};

pub const REQUEST_BYTES: usize = 18 * 1_048_576;
pub const CONFIG_SCHEMA: &str = "origin.virtual-io/0.1";
pub const RESULT_SCHEMA: &str = "origin.virtual-io-result/0.1";
const MAX_ENTRIES_PER_KIND: usize = 64;
const MAX_FILE_BYTES: usize = 1_048_576;
const MAX_SEED_BYTES: usize = 8 * MAX_FILE_BYTES;
const MAX_PATH_BYTES: usize = 4096;

pub struct Configuration {
    pub host: IoHost,
    pub volume: MemoryVolume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for ConfigError {}
fn error(message: impl fmt::Display) -> ConfigError {
    // Invalid host data must not turn an error into a request-sized response.
    ConfigError(message.to_string().chars().take(512).collect())
}

struct LimitedList<T, const N: usize>(Vec<T>);
impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for LimitedList<T, N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<T, const N: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> de::Visitor<'de> for Visitor<T, N> {
            type Value = LimitedList<T, N>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "an array with at most {N} entries")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                for _ in 0..N {
                    let Some(value) = seq.next_element()? else {
                        return Ok(LimitedList(values));
                    };
                    values.push(value);
                }
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::custom("virtual IO entry count exceeds limit"));
                }
                Ok(LimitedList(values))
            }
        }
        deserializer.deserialize_seq(Visitor::<T, N>(PhantomData))
    }
}

struct PathName(String);
impl<'de> Deserialize<'de> for PathName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = PathName;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded UTF-8 virtual path")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                if value.len() > MAX_PATH_BYTES {
                    return Err(E::custom("virtual path exceeds byte limit"));
                }
                Ok(PathName(value.to_owned()))
            }
        }
        deserializer.deserialize_str(Visitor)
    }
}
struct FileHex(String);
impl<'de> Deserialize<'de> for FileHex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = FileHex;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("bounded canonical lowercase hexadecimal bytes")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                if value.len() > MAX_FILE_BYTES * 2 {
                    return Err(E::custom("seed file exceeds byte limit"));
                }
                if !value.len().is_multiple_of(2)
                    || !value
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(E::custom(
                        "file bytes must be canonical lowercase hexadecimal",
                    ));
                }
                Ok(FileHex(value.to_owned()))
            }
        }
        deserializer.deserialize_str(Visitor)
    }
}
struct ConfigVersion;
impl<'de> Deserialize<'de> for ConfigVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = ConfigVersion;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(CONFIG_SCHEMA)
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                if value != CONFIG_SCHEMA {
                    return Err(E::custom("unsupported virtual IO configuration version"));
                }
                Ok(ConfigVersion)
            }
        }
        deserializer.deserialize_str(Visitor)
    }
}

// A custom enum makes nullable roots required fields: omission is not a grant.
enum Root {
    None(()),
    Directory(PathName),
}
impl<'de> Deserialize<'de> for Root {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = Root;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("null or a bounded UTF-8 virtual grant root")
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Root::None(()))
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                if value.len() > MAX_PATH_BYTES {
                    return Err(E::custom("virtual grant root exceeds byte limit"));
                }
                Ok(Root::Directory(PathName(value.to_owned())))
            }
        }
        // Reject wrong containers immediately rather than buffering an untagged
        // enum's arbitrary Content tree. Missing required fields still reject.
        deserializer.deserialize_any(Visitor)
    }
}
impl Root {
    fn directory(
        &self,
        volume: &MemoryVolume,
    ) -> Result<Option<crate::host_io::MemoryDirectory>, ConfigError> {
        match self {
            Self::None(()) => Ok(None),
            Self::Directory(PathName(path)) if path.is_empty() => Ok(Some(volume.root())),
            Self::Directory(PathName(path)) => volume
                .directory(path)
                .map(Some)
                .map_err(|e| error(format!("invalid virtual grant root: {e:?}"))),
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Policy {
    ExplicitAuthority,
    AmbientCompatible,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedFile {
    path: PathName,
    bytes_hex: FileHex,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeLimits {
    entries: u32,
    bytes: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferLimits {
    operations: u32,
    authority_operations: u32,
    resources: u32,
    file_bytes: u64,
    read_bytes: u64,
    write_bytes: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema_version: ConfigVersion,
    directories: LimitedList<PathName, MAX_ENTRIES_PER_KIND>,
    files: LimitedList<SeedFile, MAX_ENTRIES_PER_KIND>,
    read_root: Root,
    create_root: Root,
    policy: Policy,
    #[serde(default)]
    volume_limits: Option<VolumeLimits>,
    #[serde(default)]
    io_limits: Option<TransferLimits>,
}

/// Decode bounded configuration completely before making any host accessible.
pub fn decode(bytes: &[u8]) -> Result<Configuration, ConfigError> {
    if bytes.len() > REQUEST_BYTES {
        return Err(error("virtual IO configuration exceeds request byte limit"));
    }
    let request: Request = serde_json::from_slice(bytes).map_err(error)?;
    let _ = request.schema_version;
    let mut paths = BTreeSet::new();
    for path in request
        .directories
        .0
        .iter()
        .map(|p| &p.0)
        .chain(request.files.0.iter().map(|file| &file.path.0))
    {
        if !paths.insert(path) {
            return Err(error("duplicate virtual directory/file path"));
        }
    }
    drop(paths);
    let mut seeded_bytes = 0usize;
    for file in &request.files.0 {
        seeded_bytes = seeded_bytes
            .checked_add(file.bytes_hex.0.len() / 2)
            .ok_or_else(|| error("seeded virtual bytes exceed limit"))?;
        if seeded_bytes > MAX_SEED_BYTES {
            return Err(error("seeded virtual bytes exceed limit"));
        }
    }
    let volume = match request.volume_limits {
        Some(limits) => MemoryVolume::with_limits(MemoryLimits {
            entries: limits.entries,
            bytes: limits.bytes,
        })
        .map_err(|e| error(format!("invalid virtual volume limits: {e:?}")))?,
        None => MemoryVolume::new(),
    };
    let mut directories = request.directories.0;
    directories.sort_by(|a, b| {
        a.0.split('/')
            .count()
            .cmp(&b.0.split('/').count())
            .then_with(|| a.0.cmp(&b.0))
    });
    for PathName(path) in directories {
        volume
            .seed_directory(&path)
            .map_err(|e| error(format!("cannot seed virtual directory: {e:?}")))?;
    }
    for file in request.files.0 {
        let bytes = unhex(&file.bytes_hex.0);
        volume
            .seed_file(&file.path.0, &bytes)
            .map_err(|e| error(format!("cannot seed virtual file: {e:?}")))?;
    }
    let read = request.read_root.directory(&volume)?;
    let create = request.create_root.directory(&volume)?;
    let limits = request
        .io_limits
        .map_or_else(IoLimits::default, |value| IoLimits {
            operations: value.operations,
            authority_operations: value.authority_operations,
            resources: value.resources,
            file_bytes: value.file_bytes,
            read_bytes: value.read_bytes,
            write_bytes: value.write_bytes,
        });
    let policy = match request.policy {
        Policy::ExplicitAuthority => IoPolicy::ExplicitAuthority,
        Policy::AmbientCompatible => IoPolicy::AmbientCompatible,
    };
    let host = IoHost::with_memory(read, create, limits, policy).map_err(error)?;
    Ok(Configuration { host, volume })
}
/// Native executable adapter: only the explicitly selected data file is read.
#[cfg(feature = "native-host")]
pub fn load(path: &std::path::Path) -> Result<Configuration, ConfigError> {
    use std::io::Read;
    if !std::fs::metadata(path).map_err(error)?.is_file() {
        return Err(error("virtual IO configuration must be a regular file"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // If a regular entry is replaced with a FIFO after the metadata check,
        // opening must not wait for a peer before checking the pinned handle.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(error)?;
    if !file.metadata().map_err(error)?.is_file() {
        return Err(error("virtual IO configuration must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    decode(&bytes)
}
fn unhex(value: &str) -> Vec<u8> {
    let digit = |byte: u8| {
        if byte.is_ascii_digit() {
            byte - b'0'
        } else {
            byte - b'a' + 10
        }
    };
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| digit(pair[0]) * 16 + digit(pair[1]))
        .collect()
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        value.push(char::from(DIGITS[(byte >> 4) as usize]));
        value.push(char::from(DIGITS[(byte & 15) as usize]));
    }
    value
}

#[derive(Debug, Serialize)]
pub struct FileSnapshot {
    pub path: String,
    pub bytes_hex: String,
}
#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub schema_version: &'static str,
    pub boundary: &'static str,
    pub durability: &'static str,
    pub directories: Vec<String>,
    pub files: Vec<FileSnapshot>,
}
/// Actual current bytes, including created files and acknowledged abort prefixes.
pub fn snapshot(volume: &MemoryVolume) -> Snapshot {
    let value = volume.snapshot();
    Snapshot {
        schema_version: RESULT_SCHEMA,
        boundary: "virtual_directories",
        durability: "memory_only",
        directories: value.directories,
        files: value
            .files
            .into_iter()
            .map(|(path, bytes)| FileSnapshot {
                path,
                bytes_hex: hex(&bytes),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn request() -> Value {
        json!({"schema_version":CONFIG_SCHEMA,"directories":[],"files":[],
            "read_root":null,"create_root":null,"policy":"explicit_authority"})
    }
    fn rejected(value: &Value) {
        assert!(decode(&serde_json::to_vec(value).unwrap()).is_err());
    }

    #[test]
    fn raw_unicode_volume_has_sorted_actual_bytes_and_explicit_roots() {
        let mut value = request();
        value["directories"] = json!(["data/nested", "out", "data"]);
        value["files"] = json!([
            {"path":"data/nested/বাংলা.txt","bytes_hex":"00ff0d0a"},
            {"path":"out/empty","bytes_hex":""}
        ]);
        value["read_root"] = json!("data");
        value["create_root"] = json!("out");
        let configuration = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(configuration.host.report()).unwrap()["scoped_boundary"],
            "virtual_directories"
        );
        let result = serde_json::to_value(snapshot(&configuration.volume)).unwrap();
        assert_eq!(result["schema_version"], RESULT_SCHEMA);
        assert_eq!(result["durability"], "memory_only");
        assert_eq!(result["directories"], json!(["data", "data/nested", "out"]));
        assert_eq!(result["files"], value["files"]);
    }

    #[test]
    fn duplicate_unknown_missing_and_noncanonical_data_are_rejected() {
        let bytes = br#"{"schema_version":"origin.virtual-io/0.1","schema_version":"origin.virtual-io/0.1","directories":[],"files":[],"read_root":null,"create_root":null,"policy":"explicit_authority"}"#;
        assert!(decode(bytes).is_err());
        for field in [
            "schema_version",
            "directories",
            "files",
            "read_root",
            "create_root",
            "policy",
        ] {
            let mut value = request();
            value.as_object_mut().unwrap().remove(field);
            rejected(&value);
        }
        for (field, replacement) in [
            ("source", json!("print(1);")),
            ("ir", json!({})),
            ("schema_version", json!("origin.virtual-io/9")),
            ("policy", json!("implicit")),
        ] {
            let mut value = request();
            value[field] = replacement;
            rejected(&value);
        }
        for root in [
            json!([]),
            json!({}),
            json!(true),
            json!(42),
            json!([null, {"nested":[]}]),
            json!("x".repeat(MAX_PATH_BYTES + 1)),
        ] {
            for field in ["read_root", "create_root"] {
                let mut value = request();
                value[field] = root.clone();
                rejected(&value);
            }
        }
        for encoded in ["f", "FF", "aG==", "0x12", "éé", "12\n"] {
            let mut value = request();
            value["files"] = json!([{"path":"file","bytes_hex":encoded}]);
            rejected(&value);
        }
        let mut value = request();
        value["files"] = json!([{"path":"a","bytes_hex":"00","unknown":false}]);
        rejected(&value);
        assert!(decode(b"{} {}").is_err());
        assert!(decode(&[255]).is_err());
    }

    #[test]
    fn paths_cannot_alias_or_escape_and_parents_must_exist() {
        for path in [
            "",
            "../file",
            "/file",
            "a/../file",
            "a//file",
            "a\\file",
            "CON",
            "missing/file",
        ] {
            let mut value = request();
            value["files"] = json!([{"path":path,"bytes_hex":"00"}]);
            rejected(&value);
        }
        let mut value = request();
        value["directories"] = json!(["a", "a"]);
        rejected(&value);
        value["directories"] = json!(["a"]);
        value["files"] = json!([{"path":"a","bytes_hex":""}]);
        rejected(&value);
        value["files"] = json!([{"path":"a/x","bytes_hex":"00"},{"path":"a/x","bytes_hex":"01"}]);
        rejected(&value);
        value["files"] = json!([]);
        value["read_root"] = json!("missing");
        rejected(&value);
        value["read_root"] = json!("");
        assert!(decode(&serde_json::to_vec(&value).unwrap()).is_ok());
    }

    #[test]
    fn transfer_and_storage_limits_cannot_raise_host_ceilings() {
        let limits = json!({"operations":256,"authority_operations":256,"resources":32,
            "file_bytes":1048576,"read_bytes":8388608,"write_bytes":8388608});
        for (field, replacement) in [
            ("operations", json!(257)),
            ("authority_operations", json!(257)),
            ("resources", json!(33)),
            ("file_bytes", json!(1048577)),
            ("read_bytes", json!(8388609)),
            ("write_bytes", json!(8388609)),
            ("operations", json!(-1)),
            ("operations", json!(true)),
            ("file_bytes", json!(1.5)),
            ("unknown", json!(0)),
        ] {
            let mut value = request();
            value["io_limits"] = limits.clone();
            value["io_limits"][field] = replacement;
            rejected(&value);
        }
        for limits in [
            json!({"entries":1025,"bytes":8388608}),
            json!({"entries":1024,"bytes":8388609}),
            json!({"entries":1}),
            json!({"entries":0,"bytes":0,"unknown":0}),
        ] {
            let mut value = request();
            value["volume_limits"] = limits;
            rejected(&value);
        }
        let mut value = request();
        value["volume_limits"] = json!({"entries":0,"bytes":0});
        assert!(decode(&serde_json::to_vec(&value).unwrap()).is_ok());
        value["files"] = json!([{"path":"a","bytes_hex":""}]);
        rejected(&value);
    }

    #[test]
    fn request_entry_file_path_and_aggregate_seed_limits_are_enforced() {
        assert!(decode(&vec![b' '; REQUEST_BYTES + 1]).is_err());
        let mut value = request();
        value["directories"] = json!((0..65).map(|n| format!("d{n}")).collect::<Vec<_>>());
        rejected(&value);
        value["directories"] = json!([]);
        value["files"] = json!(
            (0..65)
                .map(|n| json!({"path":format!("f{n}"),"bytes_hex":""}))
                .collect::<Vec<_>>()
        );
        rejected(&value);
        value["files"] = json!([{"path":"x".repeat(MAX_PATH_BYTES+1),"bytes_hex":""}]);
        rejected(&value);
        value["files"] = json!([{"path":"a","bytes_hex":"00".repeat(MAX_FILE_BYTES+1)}]);
        rejected(&value);
        value["files"] = json!(
            (0..17)
                .map(|n| json!({"path":format!("f{n}"),"bytes_hex":"00".repeat(MAX_FILE_BYTES/2)}))
                .collect::<Vec<_>>()
        );
        let bytes = serde_json::to_vec(&value).unwrap();
        assert!(bytes.len() < REQUEST_BYTES);
        assert!(
            decode(&bytes)
                .err()
                .unwrap()
                .to_string()
                .contains("seeded virtual bytes")
        );
    }
}
