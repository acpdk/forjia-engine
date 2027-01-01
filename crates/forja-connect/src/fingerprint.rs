use crate::Problem;

/// The bytes that 64 digits write.
pub fn bytes_of(fingerprint: &str) -> Result<[u8; 32], Problem> {
    let wrong = || Problem::new("the fingerprint must be 64 digits from 0 to f", fingerprint);
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(wrong());
    }
    let mut bytes = [0; 32];
    for (byte, digits) in bytes.iter_mut().zip(fingerprint.as_bytes().chunks(2)) {
        let digits = std::str::from_utf8(digits).map_err(|_| wrong())?;
        *byte = u8::from_str_radix(digits, 16).map_err(|_| wrong())?;
    }
    Ok(bytes)
}
