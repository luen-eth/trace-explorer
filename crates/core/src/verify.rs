//! Contract verification primitives: comparing on-chain runtime bytecode
//! against an artifact, and recording what the comparison did and did not
//! tolerate. A match that ignored anything says exactly where.

use alloy_primitives::B256;
use serde_json::{json, Value};

/// Result of comparing deployed bytecode with an artifact runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum BytecodeMatch {
    /// Byte for byte identical.
    Full,
    /// Identical except for embedded values (immutable variables, library
    /// placeholders). The windows are recorded so the match is exact about
    /// what it ignored.
    Immutable { windows: Vec<ImmutableWindow> },
    /// Different outside the recorded windows.
    Mismatch { differing: usize },
}

/// One region of runtime bytecode that differed from the artifact and was
/// accepted as an embedded value: an immutable address, a library link, or
/// another recorded substitution.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ImmutableWindow {
    /// Offset into the runtime bytecode.
    pub start: usize,
    /// Length in bytes of the differing region.
    pub length: usize,
    /// What the node actually had there, when the caller recorded it.
    pub observed: Option<String>,
}

impl BytecodeMatch {
    pub fn is_match(&self) -> bool {
        matches!(self, BytecodeMatch::Full | BytecodeMatch::Immutable { .. })
    }

    /// The database `verification` column value: full / partial / unverified.
    /// A match that tolerated immutable windows is "partial" — honest about
    /// what it did not compare byte for byte.
    pub fn verification_status(&self) -> &'static str {
        match self {
            BytecodeMatch::Full => "full",
            BytecodeMatch::Immutable { .. } => "partial",
            BytecodeMatch::Mismatch { .. } => "unverified",
        }
    }

    /// The database `match_type` column value.
    pub fn match_type(&self) -> &'static str {
        match self {
            BytecodeMatch::Full => "full",
            BytecodeMatch::Immutable { .. } => "immutable",
            BytecodeMatch::Mismatch { .. } => "mismatch",
        }
    }

    /// `immutable_refs` JSON: every accepted window, or null when the match
    /// was exact.
    pub fn immutable_refs(&self) -> Value {
        match self {
            BytecodeMatch::Immutable { windows } => Value::Array(
                windows
                    .iter()
                    .map(|w| {
                        json!({
                            "start": w.start,
                            "length": w.length,
                            "observed": w.observed,
                        })
                    })
                    .collect(),
            ),
            _ => Value::Null,
        }
    }
}

/// A difference is tolerated only when it is confined to a small number of
/// windows: contiguous runs of differing bytes (a Solidity immutable inlined
/// at each of its use sites, or a library link) separated by matching code.
/// Everything outside the windows must match byte for byte, and the differing
/// bytes must stay a small fraction of the code, so a wholesale substitution
/// is still rejected. Every accepted window is recorded with what the node
/// actually carried there, so the match never hides more than it ignored.
const WINDOW_GAP: usize = 32;
const MAX_WINDOWS: usize = 16;
/// Differing bytes above this fraction of the code are not embedded constants.
const MAX_DIFF_FRACTION_NUM: usize = 1;
const MAX_DIFF_FRACTION_DEN: usize = 10;

pub fn compare_runtime_code(artifact: &[u8], onchain: &[u8]) -> BytecodeMatch {
    if artifact == onchain {
        return BytecodeMatch::Full;
    }
    if artifact.len() != onchain.len() {
        return BytecodeMatch::Mismatch {
            differing: artifact.len().abs_diff(onchain.len()),
        };
    }
    let diffs: Vec<usize> = artifact
        .iter()
        .zip(onchain.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i)
        .collect();
    if diffs.len() * MAX_DIFF_FRACTION_DEN
        > onchain.len() * MAX_DIFF_FRACTION_NUM
    {
        return BytecodeMatch::Mismatch {
            differing: diffs.len(),
        };
    }
    // Group the differing bytes into windows: a new window opens whenever the
    // next difference is further than WINDOW_GAP bytes away from the previous
    // one. A window spans its first to its last differing byte.
    let mut windows = Vec::new();
    let mut i = 0;
    while i < diffs.len() {
        let first = diffs[i];
        let mut last = first;
        let mut j = i + 1;
        while j < diffs.len() && diffs[j] - last <= WINDOW_GAP {
            last = diffs[j];
            j += 1;
        }
        windows.push(ImmutableWindow {
            start: first,
            length: last - first + 1,
            observed: Some(format!("0x{}", hex(&onchain[first..=last]))),
        });
        i = j;
    }
    if windows.len() > MAX_WINDOWS {
        return BytecodeMatch::Mismatch {
            differing: diffs.len(),
        };
    }
    BytecodeMatch::Immutable { windows }
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// keccak256 of runtime bytecode, for the `code_hash` comparison column.
pub fn runtime_hash(bytes: &[u8]) -> B256 {
    alloy_primitives::keccak256(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_code_is_full() {
        let code = [0x60u8; 64];
        assert_eq!(compare_runtime_code(&code, &code), BytecodeMatch::Full);
        assert_eq!(BytecodeMatch::Full.verification_status(), "full");
    }

    #[test]
    fn a_single_differing_byte_is_recorded_as_partial() {
        // A one-byte difference is what a small immutable (a uint8, a bool)
        // looks like in the runtime. It is tolerated but recorded, never
        // silently passed as a full match.
        let a = [0x60u8; 64];
        let mut b = [0x60u8; 64];
        b[30] = 0x61;
        let m = compare_runtime_code(&a, &b);
        assert_eq!(m.verification_status(), "partial");
        match &m {
            BytecodeMatch::Immutable { windows } => {
                assert_eq!(windows.len(), 1);
                assert_eq!(windows[0].start, 30);
                assert_eq!(windows[0].length, 1);
                assert_eq!(windows[0].observed.as_deref(), Some("0x61"));
            }
            other => panic!("expected immutable match, got {other:?}"),
        }
    }

    #[test]
    fn an_immutable_address_is_partial_with_a_recorded_window() {
        let mut a = [0x60u8; 512];
        let mut b = [0x60u8; 512];
        // The artifact has a placeholder where the on-chain code carries an
        // embedded 20-byte address.
        for i in 20..40 {
            b[i] = 0xaa;
        }
        let m = compare_runtime_code(&a, &b);
        assert_eq!(m.verification_status(), "partial");
        assert_eq!(m.match_type(), "immutable");
        match &m {
            BytecodeMatch::Immutable { windows } => {
                assert_eq!(windows.len(), 1);
                assert_eq!(windows[0].start, 20);
                assert_eq!(windows[0].length, 20);
                assert!(m.immutable_refs().is_array());
            }
            other => panic!("expected immutable match, got {other:?}"),
        }
    }

    #[test]
    fn more_than_the_allowed_windows_is_a_mismatch() {
        // 17 single-byte differences, each more than WINDOW_GAP away from the
        // next: far too many separate embedded regions to be constants.
        let a = [0x60u8; 600];
        let mut b = [0x60u8; 600];
        for k in 0..17 {
            b[10 + k * 35] = 0xbb;
        }
        assert!(matches!(
            compare_runtime_code(&a, &b),
            BytecodeMatch::Mismatch { .. }
        ));
    }

    #[test]
    fn a_large_differing_fraction_is_a_mismatch() {
        // Scattered differences covering more than a tenth of the code are a
        // substitution, not embedded constants.
        let a = [0x60u8; 200];
        let mut b = [0x60u8; 200];
        for k in 0..25 {
            b[k * 8] = 0xbb;
        }
        assert!(matches!(
            compare_runtime_code(&a, &b),
            BytecodeMatch::Mismatch { .. }
        ));
    }

    #[test]
    fn different_lengths_are_a_mismatch() {
        let a = [0x60u8; 64];
        let b = [0x60u8; 65];
        assert!(matches!(
            compare_runtime_code(&a, &b),
            BytecodeMatch::Mismatch { .. }
        ));
    }
}