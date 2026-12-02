//! Byte-faithful environment and diagnostic helpers used by the command.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

pub fn os_bytes(value: &OsStr) -> &[u8] {
    value.as_bytes()
}

pub fn os_string(bytes: &[u8]) -> OsString {
    OsString::from_vec(bytes.to_vec())
}

fn var_bytes(name: &str) -> Option<Vec<u8>> {
    std::env::var_os(name).map(|value| value.as_bytes().to_vec())
}

fn is_executable(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

fn find_in_path(tool: &[u8]) -> Option<PathBuf> {
    let tool_path = Path::new(OsStr::from_bytes(tool));
    if tool.contains(&b'/') {
        return is_executable(tool_path).then(|| tool_path.to_path_buf());
    }
    let path = var_bytes("PATH").unwrap_or_default();
    for component in path.split(|byte| *byte == b':') {
        let base = if component.is_empty() {
            PathBuf::from(".")
        } else {
            PathBuf::from(os_string(component))
        };
        let candidate = base.join(tool_path);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// The path used to execute the command, matching the shell diagnostic name.
pub fn invocation_name_of(argv0: &OsStr) -> Vec<u8> {
    let raw = argv0.as_bytes();
    if raw.contains(&b'/') {
        return raw.to_vec();
    }
    find_in_path(raw)
        .map(|path| path.as_os_str().as_bytes().to_vec())
        .unwrap_or_else(|| raw.to_vec())
}

pub fn status_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        code
    } else if let Some(signal) = status.signal() {
        128 + signal
    } else {
        1
    }
}

fn write_stream(mut stream: impl Write, bytes: &[u8]) {
    match stream.write_all(bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => std::process::exit(141),
        Err(_) => std::process::exit(1),
    }
    let _ = stream.flush();
}

pub fn err(bytes: &[u8]) {
    write_stream(io::stderr(), bytes);
}

fn os_error_text(error: &io::Error) -> String {
    let text = error.to_string();
    match text.find(" (os error ") {
        Some(position) => text[..position].to_string(),
        None => text,
    }
}

pub fn not_found_message(program: &[u8], line: u32, tool: &[u8]) -> Vec<u8> {
    let mut message = Vec::new();
    message.extend_from_slice(program);
    message.extend_from_slice(format!(": line {line}: ").as_bytes());
    message.extend_from_slice(tool);
    message.extend_from_slice(b": command not found\n");
    message
}

pub fn path_failure_message(program: &[u8], line: u32, path: &[u8], error: &io::Error) -> Vec<u8> {
    let mut message = Vec::new();
    message.extend_from_slice(program);
    message.extend_from_slice(format!(": line {line}: ").as_bytes());
    message.extend_from_slice(path);
    message.extend_from_slice(b": ");
    message.extend_from_slice(os_error_text(error).as_bytes());
    message.push(b'\n');
    message
}
