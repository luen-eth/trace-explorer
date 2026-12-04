use alloy_primitives::{Address, B256, U256};
use anyhow::{anyhow, bail, Result};
use bigdecimal::BigDecimal;
use num_bigint::{BigInt, Sign};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;

/// Parse a quantity such as "0x1b4" into a u64.
pub fn hex_u64(v: &Value) -> Option<u64> {
    let s = v.as_str()?;
    let s = s.strip_prefix("0x").unwrap_or(s);
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, 16).ok()
}

pub fn hex_u64_str(v: &str) -> Option<u64> {
    let s = v.strip_prefix("0x").unwrap_or(v);
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, 16).ok()
}

/// Parse a JSON-RPC quantity into U256 without truncation.
pub fn hex_u256(v: &Value) -> Option<U256> {
    let s = v.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.is_empty() {
        return Some(U256::ZERO);
    }
    let padded = format!("{:0>64}", raw);
    let bytes = hex::decode(&padded).ok()?;
    Some(U256::from_be_slice(&bytes))
}

pub fn u256_or_zero(v: Option<&Value>) -> U256 {
    v.and_then(hex_u256).unwrap_or(U256::ZERO)
}

pub fn hex_b256(v: &Value) -> Option<B256> {
    let s = v.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.len() != 64 {
        return None;
    }
    let bytes = hex::decode(raw).ok()?;
    Some(B256::from_slice(&bytes))
}

pub fn hex_address(v: &Value) -> Option<Address> {
    let s = v.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.len() != 40 {
        return None;
    }
    let bytes = hex::decode(raw).ok()?;
    Some(Address::from_slice(&bytes))
}

/// Decode a 0x-prefixed hex string into bytes (empty string -> empty vec).
pub fn hex_bytes(v: &Value) -> Option<Vec<u8>> {
    let s = v.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    hex::decode(raw).ok()
}

pub fn opt_hex_b256(v: Option<&Value>) -> Option<B256> {
    v.and_then(hex_b256)
}

pub fn opt_hex_address(v: Option<&Value>) -> Option<Address> {
    v.and_then(hex_address)
}

pub fn addr_opt_hex(a: Option<Address>) -> Option<String> {
    a.map(|a| a.to_checksum(None))
}

/// Convert U256 into a NUMERIC(78,0) value. Never goes through f64.
pub fn u256_to_dec(v: U256) -> BigDecimal {
    let bytes = v.to_be_bytes::<32>();
    BigDecimal::from(BigInt::from_bytes_be(Sign::Plus, &bytes))
}

/// Plain decimal rendering, never scientific notation: a JSON number string
/// such as "7000000000000000000" can be parsed by BigInt, "7e+18" cannot.
/// Expand a NUMERIC value into its full digit string. PostgreSQL hands the
/// driver a value such as 1E+5 (bigint 1, scale -5) for 100000; dropping the
/// scale would silently divide by 10^5.
fn numeric_digits(value: &BigDecimal) -> (bool, String) {
    let (bi, scale) = value.clone().into_bigint_and_exponent();
    let negative = bi.sign() == Sign::Minus;
    let mut digits = bi.magnitude().to_string();
    if scale > 0 {
        let d = scale as usize;
        if digits.len() <= d {
            digits = format!("{}{}", "0".repeat(d - digits.len() + 1), digits);
        }
        let split = digits.len() - d;
        digits.insert(split, '.');
    } else if scale < 0 {
        digits.push_str(&"0".repeat((-scale) as usize));
    }
    (negative, digits)
}

/// Render a NUMERIC(78,0) as a decimal with `decimals` places, trimming
/// trailing zeros: 5801464200000000 with 18 -> "0.0058014642".
pub fn format_units(value: &BigDecimal, decimals: u32) -> String {
    let (negative, mut digits) = numeric_digits(value);
    let sign = if negative { "-" } else { "" };
    let d = decimals as usize;
    if d == 0 {
        return format!("{sign}{digits}");
    }
    if digits.len() <= d {
        digits = format!("{}{}", "0".repeat(d - digits.len() + 1), digits);
    }
    let split = digits.len() - d;
    let mut whole = digits[..split].to_string();
    let mut frac = digits[split..].to_string();
    while frac.ends_with('0') {
        frac.pop();
    }
    if whole.is_empty() {
        whole = "0".to_string();
    }
    if frac.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac}")
    }
}

pub fn plain_dec(value: &BigDecimal) -> String {
    let (negative, mut digits) = numeric_digits(value);
    if digits.contains('.') {
        while digits.ends_with('0') {
            digits.pop();
        }
        if digits.ends_with('.') {
            digits.pop();
        }
    }
    if negative {
        format!("-{digits}")
    } else {
        digits
    }
}

pub fn option_u256_to_dec(v: Option<U256>) -> Option<BigDecimal> {
    v.map(u256_to_dec)
}

pub fn u64_to_dec(v: u64) -> BigDecimal {
    BigDecimal::from(v as i128)
}

/// Convert a NUMERIC(78,0) back into U256 (used for JSON rendering).
pub fn dec_to_u256(v: &BigDecimal) -> Result<U256> {
    let (bi, scale) = v.clone().into_bigint_and_exponent();
    if scale != 0 {
        bail!("decimal with scale {scale} cannot be represented as an EVM uint256");
    }
    if bi.sign() == Sign::Minus {
        bail!("negative value cannot be represented as an EVM uint256");
    }
    let (_, bytes) = bi.to_bytes_be();
    if bytes.len() > 32 {
        return Err(anyhow!("value exceeds 256 bits"));
    }
    let mut buf = [0u8; 32];
    buf[32 - bytes.len()..].copy_from_slice(&bytes);
    Ok(U256::from_be_slice(&buf))
}

pub fn dec_to_u256_or_zero(v: &BigDecimal) -> U256 {
    dec_to_u256(v).unwrap_or(U256::ZERO)
}

/// JSON rendering rule: integer values are emitted as decimal strings, never as
/// IEEE-754 numbers, so 18-decimal balances stay exact end to end.
pub fn u256_json(v: Option<&BigDecimal>) -> Value {
    match v {
        Some(d) => Value::String(d.to_string()),
        None => Value::Null,
    }
}

pub fn u256_hex_json(v: Option<&BigDecimal>) -> Value {
    match v.and_then(|d| dec_to_u256(d).ok()) {
        Some(u) => Value::String(format!("0x{u:x}")),
        None => Value::Null,
    }
}

pub fn bytes_hex(b: Option<&[u8]>) -> Value {
    match b {
        Some(b) => Value::String(format!("0x{}", hex::encode(b))),
        None => Value::Null,
    }
}

pub fn b256_str(b: Option<&[u8]>) -> Value {
    match b {
        Some(b) if b.len() == 32 => Value::String(format!("0x{}", hex::encode(b))),
        _ => Value::Null,
    }
}

pub fn addr_str(a: Option<&[u8]>) -> Value {
    match a {
        Some(a) if a.len() == 20 => {
            Value::String(Address::from_slice(a).to_checksum(None))
        }
        _ => Value::Null,
    }
}

pub fn ts_to_rfc3339(ts: i64) -> String {
    match Utc.timestamp_opt(ts, 0) {
        chrono::LocalResult::Single(dt) => dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        _ => String::new(),
    }
}

pub fn now_secs() -> i64 {
    Utc::now().timestamp()
}

pub fn parse_ts(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp())
}

/// Accept both decimal and 0x-hex block identifiers from clients.
pub fn parse_block_id(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x") {
        u64::from_str_radix(h, 16).ok()
    } else {
        s.parse::<u64>().ok()
    }
}

/// A block hash is exactly 32 bytes of hex; a transaction hash likewise.
pub fn is_hash_string(s: &str) -> bool {
    let raw = s.strip_prefix("0x").unwrap_or(s);
    raw.len() == 64 && raw.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_address_string(s: &str) -> bool {
    let raw = s.strip_prefix("0x").unwrap_or(s);
    raw.len() == 40 && raw.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn parse_address(s: &str) -> Option<Address> {
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.len() != 40 {
        return None;
    }
    let bytes = hex::decode(raw).ok()?;
    Some(Address::from_slice(&bytes))
}

pub fn parse_b256(s: &str) -> Option<B256> {
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.len() != 64 {
        return None;
    }
    let bytes = hex::decode(raw).ok()?;
    Some(B256::from_slice(&bytes))
}

pub fn short_hash(h: &[u8]) -> String {
    let s = hex::encode(h);
    if s.len() <= 16 {
        s
    } else {
        format!("0x{}…{}", &s[..8], &s[s.len() - 6..])
    }
}

pub mod hex {
    pub fn decode(s: &str) -> Result<Vec<u8>, String> {
        let s = s.trim();
        if s.len() % 2 != 0 {
            return Err("odd length hex".to_string());
        }
        let mut out = Vec::with_capacity(s.len() / 2);
        let bytes = s.as_bytes();
        for i in (0..bytes.len()).step_by(2) {
            let hi = val(bytes[i])?;
            let lo = val(bytes[i + 1])?;
            out.push(hi << 4 | lo);
        }
        Ok(out)
    }

    pub fn encode(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            s.push(HEX[(b >> 4) as usize] as char);
            s.push(HEX[(b & 0xf) as usize] as char);
        }
        s
    }

    fn val(c: u8) -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err("invalid hex digit".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_u256_is_exact_at_256_bits() {
        let max = Value::String(format!("0x{}", "f".repeat(64)));
        let v = hex_u256(&max).unwrap();
        assert_eq!(v, U256::MAX);
        let back = u256_to_dec(v);
        let round = dec_to_u256(&back).unwrap();
        assert_eq!(round, U256::MAX);
    }

    #[test]
    fn hex_u256_rejects_overflow() {
        let too_big = Value::String(format!("0x1{}", "0".repeat(64)));
        assert!(hex_u256(&too_big).is_none());
    }

    #[test]
    fn scientific_numeric_is_expanded() {
        use std::str::FromStr;
        // PostgreSQL returns 1E+5 (bigint 1, scale -5) for 100000.
        let v = BigDecimal::from_str("1E+5").unwrap();
        assert_eq!(plain_dec(&v), "100000");
        let v = BigDecimal::from_str("2E+9").unwrap();
        assert_eq!(plain_dec(&v), "2000000000");
        let v = BigDecimal::from_str("5.8014642E+15").unwrap();
        assert_eq!(plain_dec(&v), "5801464200000000");
        assert_eq!(format_units(&v, 18), "0.0058014642");
        assert_eq!(format_units(&BigDecimal::from_str("6E+7").unwrap(), 9), "0.06");
    }

    #[test]
    fn decimals_never_defaulted() {
        // 18-decimal style value survives NUMERIC round trip.
        let v = U256::from(1_000_000_000_000_000_000u128);
        let d = u256_to_dec(v);
        assert_eq!(d.to_string(), "1000000000000000000");
        assert_eq!(dec_to_u256(&d).unwrap(), v);
    }

    #[test]
    fn address_rendering_is_checksummed() {
        let raw = "0xf023e96f1e0def0ea9cfc1b70562544b58458388";
        let a = parse_address(raw).unwrap();
        let rendered = a.to_checksum(None);
        assert_eq!(rendered.to_ascii_lowercase(), raw);
        // A checksummed address must carry at least one upper-case hex nibble.
        assert!(rendered.chars().skip(2).any(|c| c.is_ascii_uppercase()));
    }

    #[test]
    fn block_ids_accept_hex_and_decimal() {
        assert_eq!(parse_block_id("0x1e"), Some(30));
        assert_eq!(parse_block_id("30"), Some(30));
        assert_eq!(parse_block_id("no"), None);
    }

    #[test]
    fn hex_roundtrip_bytes() {
        let b = vec![0u8, 1, 2, 255];
        assert_eq!(hex::decode(&hex::encode(&b)).unwrap(), b);
    }
}
