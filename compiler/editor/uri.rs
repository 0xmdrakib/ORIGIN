use std::path::{Component, Path, PathBuf};

pub fn from_path(path: &Path) -> Result<String, &'static str> {
    let raw = path.to_str().ok_or("path is not UTF-8")?;
    if raw.len() > crate::analysis::URI_BYTES {
        return Err("path exceeds URI byte limit (327680)");
    }
    let value = raw.replace('\\', "/");
    let value = value.strip_prefix("//?/").unwrap_or(&value);
    if !path.is_absolute() || value.starts_with("//") {
        return Err("only local absolute file paths are supported");
    }
    let mut uri = if value.starts_with('/') {
        "file://".to_owned()
    } else {
        "file:///".to_owned()
    };
    for byte in value.bytes() {
        let width = if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            1
        } else {
            3
        };
        if uri.len() + width > crate::analysis::URI_BYTES {
            return Err("encoded URI exceeds byte limit (327680)");
        }
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            uri.push(byte as char);
        } else {
            use std::fmt::Write;
            write!(uri, "%{byte:02X}").expect("String write");
        }
    }
    Ok(uri)
}

pub fn to_path(uri: &str) -> Result<PathBuf, &'static str> {
    if uri.len() > crate::analysis::URI_BYTES {
        return Err("URI exceeds byte limit (327680)");
    }
    let value = uri
        .strip_prefix("file://")
        .ok_or("only file URIs are supported")?;
    let value = value.strip_prefix("localhost/").map_or(value, |p| p);
    // localhost has lost its leading slash on Unix/drive separator on Windows.
    let local = if uri.starts_with("file://localhost/") {
        format!("/{value}")
    } else {
        value.to_owned()
    };
    if !local.starts_with('/') || local.contains(['?', '#', '\\']) {
        return Err("file URI must have an empty/localhost authority and an escaped absolute path");
    }
    let bytes = local.as_bytes();
    let mut decoded = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let pair = bytes.get(at + 1..at + 3).ok_or("incomplete URI escape")?;
            let hex = std::str::from_utf8(pair).map_err(|_| "invalid URI escape")?;
            decoded.push(u8::from_str_radix(hex, 16).map_err(|_| "invalid URI escape")?);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| "URI path is not UTF-8")?;
    if decoded.contains(['\0', '\\']) {
        return Err("invalid URI path character");
    }
    if decoded.split('/').any(|part| part == "." || part == "..") {
        return Err("file URI path must be normalized");
    }
    #[cfg(windows)]
    let decoded = decoded.strip_prefix('/').unwrap_or(&decoded).to_owned();
    let path = PathBuf::from(decoded);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("file URI path must be absolute and normalized");
    }
    Ok(path)
}

pub fn relative(root: &Path, uri: &str) -> Result<String, &'static str> {
    let path = to_path(uri)?;
    // Preserve lexical module identity, including in-root symlink aliases.
    // Canonicalization validates containment without changing the overlay key.
    let root_text = root.to_str().ok_or("root is not UTF-8")?;
    let root = Path::new(root_text.strip_prefix("\\\\?\\").unwrap_or(root_text));
    let mut components = path.components();
    for expected in root.components() {
        let actual = components
            .next()
            .ok_or("document is outside workspace root")?;
        let matches = actual == expected
            || (cfg!(windows)
                && actual
                    .as_os_str()
                    .to_str()
                    .zip(expected.as_os_str().to_str())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)));
        if !matches {
            return Err("document is outside workspace root");
        }
    }
    let relative = components.as_path();
    let value = relative
        .to_str()
        .ok_or("module path is not UTF-8")?
        .replace('\\', "/");
    crate::analysis::module_path(&value)?;
    let mut existing = path;
    while !existing.exists() {
        if !existing.pop() {
            return Err("cannot resolve document parent");
        }
    }
    let canonical = std::fs::canonicalize(existing).map_err(|_| "cannot resolve document path")?;
    let canonical_root = std::fs::canonicalize(root).map_err(|_| "cannot resolve root")?;
    if !canonical.starts_with(canonical_root) {
        return Err("canonical document escapes workspace root");
    }
    Ok(value)
}
