//! Byte-level text helpers used by the command.

/// `basename PATH`: the last component, ignoring trailing slashes unless the
/// whole path is slashes.
pub fn basename(path: &[u8]) -> &[u8] {
    if path.is_empty() {
        return path;
    }
    let mut end = path.len();
    while end > 1 && path[end - 1] == b'/' {
        end -= 1;
    }
    let trimmed = &path[..end];
    if trimmed == b"/" {
        return trimmed;
    }
    match trimmed.iter().rposition(|byte| *byte == b'/') {
        Some(position) => &trimmed[position + 1..],
        None => trimmed,
    }
}
