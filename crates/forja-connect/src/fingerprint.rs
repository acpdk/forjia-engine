use crate::Problem;

/// The bytes that 64 digits write.
pub fn bytes_of(fingerprint: &str) -> Result<[u8; 32], Problem> {
    bytes(fingerprint)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| Problem::new("the fingerprint must be 64 digits from 0 to f", fingerprint))
}

/// The bytes that `digits` write, two for each.
pub fn bytes(digits: &str) -> Option<Vec<u8>> {
    if !digits.len().is_multiple_of(2) || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let pairs = digits.as_bytes().chunks(2);
    pairs.map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}
