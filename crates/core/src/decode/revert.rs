//! Revert decoding. `Error(string)` and `Panic(uint256)` are decoded as
//! Solidity defines them; a custom error is only decoded when its ABI is provided,
//! otherwise the selector and raw payload are reported as unknown.

use alloy_primitives::U256;

use crate::util::hex;

#[derive(Debug, Clone, PartialEq)]
pub enum RevertInfo {
    ErrorString(String),
    Panic { code: u64, meaning: &'static str },
    CustomError { selector: String, signature: Option<String>, args: Option<String> },
    Unknown { selector: Option<String>, data: String },
    NoData,
}

impl RevertInfo {
    pub fn summary(&self) -> String {
        match self {
            RevertInfo::ErrorString(s) => format!("execution reverted: {s}"),
            RevertInfo::Panic { code, meaning } => {
                format!("execution reverted with panic 0x{code:02x} ({meaning})")
            }
            RevertInfo::CustomError { selector, signature, .. } => match signature {
                Some(sig) => format!("execution reverted: custom error {sig} ({selector})"),
                None => format!("execution reverted: custom error {selector} (ABI unknown)"),
            },
            RevertInfo::Unknown { selector, data } => match selector {
                Some(sel) => format!("execution reverted with unknown selector {sel} (raw {data})"),
                None => format!("execution reverted with non-standard payload ({data})"),
            },
            RevertInfo::NoData => "execution reverted without return data".to_string(),
        }
    }
}

fn panic_meaning(code: u64) -> &'static str {
    match code {
        0x00 => "generic compiler panic",
        0x01 => "assert(false)",
        0x11 => "arithmetic underflow or overflow",
        0x12 => "division or modulo by zero",
        0x21 => "invalid enum value",
        0x22 => "invalid encoded storage byte array",
        0x31 => "pop on an empty array",
        0x32 => "array index out of bounds",
        0x41 => "out of memory",
        0x51 => "call to an uninitialised internal function",
        _ => "unrecognised panic code",
    }
}

/// Decode revert data. `abi_signature` is the optional signature of a candidate
/// custom error that the caller matched by selector; it is never invented.
pub fn decode_revert(data: &[u8]) -> RevertInfo {
    if data.is_empty() {
        return RevertInfo::NoData;
    }
    if data.len() >= 4 {
        let selector = &data[..4];
        if selector == [0x08, 0xc3, 0x79, 0xa0] {
            // Error(string)
            if let Some(s) = abi_string(&data[4..]) {
                return RevertInfo::ErrorString(s);
            }
            return RevertInfo::Unknown {
                selector: Some(format!("0x{}", hex::encode(selector))),
                data: format!("0x{}", hex::encode(&data[..data.len().min(256)])),
            };
        }
        if selector == [0x4e, 0x48, 0x7b, 0x71] && data.len() >= 36 {
            let code = U256::from_be_slice(&data[4..36]);
            let code_u64: u64 = code.try_into().unwrap_or(0);
            return RevertInfo::Panic { code: code_u64, meaning: panic_meaning(code_u64) };
        }
        return RevertInfo::CustomError {
            selector: format!("0x{}", hex::encode(selector)),
            signature: None,
            args: (data.len() > 4).then(|| format!("0x{}", hex::encode(&data[4..]))),
        };
    }
    RevertInfo::Unknown { selector: None, data: format!("0x{}", hex::encode(data)) }
}

fn abi_string(data: &[u8]) -> Option<String> {
    if data.len() < 64 {
        return None;
    }
    let offset = U256::from_be_slice(&data[..32]);
    let offset: usize = offset.try_into().ok()?;
    if offset != 32 || data.len() < offset + 32 {
        return None;
    }
    let len_word = U256::from_be_slice(&data[offset..offset + 32]);
    let len: usize = len_word.try_into().ok()?;
    if len > 4096 || data.len() < offset + 32 + len {
        return None;
    }
    String::from_utf8(data[offset + 32..offset + 32 + len].to_vec()).ok()
}

/// Best effort: extract revert payload from structLogs output bytes when the
/// node returned the REVERT data but no receipt-level revert reason.
pub fn extract_revert_from_output(output: Option<&[u8]>) -> Option<RevertInfo> {
    output.filter(|o| !o.is_empty()).map(decode_revert)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(v: usize) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[24..].copy_from_slice(&(v as u64).to_be_bytes());
        b
    }

    #[test]
    fn decodes_error_string() {
        let mut data = vec![0x08, 0xc3, 0x79, 0xa0];
        data.extend(word(32));
        data.extend(word(11));
        let mut body = vec![0u8; 32];
        body[..11].copy_from_slice(b"nope reason");
        data.extend(body);
        assert_eq!(
            decode_revert(&data),
            RevertInfo::ErrorString("nope reason".to_string())
        );
    }

    #[test]
    fn decodes_panic_codes() {
        let mut data = vec![0x4e, 0x48, 0x7b, 0x71];
        data.extend(word(0x11));
        match decode_revert(&data) {
            RevertInfo::Panic { code, meaning } => {
                assert_eq!(code, 0x11);
                assert!(meaning.contains("overflow"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn custom_error_is_not_fabricated() {
        let mut data = vec![0xde, 0xad, 0xbe, 0xef];
        data.extend(word(1));
        match decode_revert(&data) {
            RevertInfo::CustomError { selector, signature, .. } => {
                assert_eq!(selector, "0xdeadbeef");
                assert!(signature.is_none());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn empty_revert_is_not_a_reason() {
        assert_eq!(decode_revert(&[]), RevertInfo::NoData);
    }
}
