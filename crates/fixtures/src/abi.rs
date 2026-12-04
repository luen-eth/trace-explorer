//! Small ABI encoder for the fixture calls. Artifacts are the ones produced by
//! the pinned `ethereum/solc:0.8.28` image in `make artifacts`.

use alloy_primitives::{keccak256, Address, B256, U256};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

pub enum Arg {
    Addr(Address),
    U256(U256),
    U64(u64),
    Str(String),
    Bytes32(B256),
    Bytes(Vec<u8>),
    U256Vec(Vec<U256>),
    Bool(bool),
}

impl Arg {
    pub fn u64(v: u64) -> Self {
        Arg::U256(U256::from(v))
    }
    pub fn str(s: impl Into<String>) -> Self {
        Arg::Str(s.into())
    }
}

pub const ARTIFACTS: &[(&str, &str, &str)] = &[
    (
        "FixtureErc20",
        include_str!("../../../fixtures/artifacts/FixtureErc20.abi"),
        include_str!("../../../fixtures/artifacts/FixtureErc20.bin"),
    ),
    (
        "FixtureErc721",
        include_str!("../../../fixtures/artifacts/FixtureErc721.abi"),
        include_str!("../../../fixtures/artifacts/FixtureErc721.bin"),
    ),
    (
        "FixtureErc1155",
        include_str!("../../../fixtures/artifacts/FixtureErc1155.abi"),
        include_str!("../../../fixtures/artifacts/FixtureErc1155.bin"),
    ),
    (
        "FixtureVault",
        include_str!("../../../fixtures/artifacts/FixtureVault.abi"),
        include_str!("../../../fixtures/artifacts/FixtureVault.bin"),
    ),
    (
        "FixtureWrappedNative",
        include_str!("../../../fixtures/artifacts/FixtureWrappedNative.abi"),
        include_str!("../../../fixtures/artifacts/FixtureWrappedNative.bin"),
    ),
    (
        "FixtureFactory",
        include_str!("../../../fixtures/artifacts/FixtureFactory.abi"),
        include_str!("../../../fixtures/artifacts/FixtureFactory.bin"),
    ),
    (
        "FactoryChild",
        include_str!("../../../fixtures/artifacts/FactoryChild.abi"),
        include_str!("../../../fixtures/artifacts/FactoryChild.bin"),
    ),
    (
        "FixtureNested",
        include_str!("../../../fixtures/artifacts/FixtureNested.abi"),
        include_str!("../../../fixtures/artifacts/FixtureNested.bin"),
    ),
    (
        "FixtureErc2309",
        include_str!("../../../fixtures/artifacts/FixtureErc2309.abi"),
        include_str!("../../../fixtures/artifacts/FixtureErc2309.bin"),
    ),
    (
        "EntryPoint",
        include_str!("../../../fixtures/artifacts/EntryPoint.abi"),
        include_str!("../../../fixtures/artifacts/EntryPoint.bin"),
    ),
];

#[derive(Clone)]
pub struct Artifact {
    pub name: String,
    pub abi: Value,
    pub bytecode: Vec<u8>,
}

pub const RUNTIME_HASHES: &[(&str, &str)] = &[
    ("FixtureErc20", include_str!("../../../fixtures/artifacts/FixtureErc20.bin-runtime")),
    ("FixtureErc721", include_str!("../../../fixtures/artifacts/FixtureErc721.bin-runtime")),
    ("FixtureErc1155", include_str!("../../../fixtures/artifacts/FixtureErc1155.bin-runtime")),
    ("FixtureVault", include_str!("../../../fixtures/artifacts/FixtureVault.bin-runtime")),
    ("FixtureWrappedNative", include_str!("../../../fixtures/artifacts/FixtureWrappedNative.bin-runtime")),
    ("FixtureFactory", include_str!("../../../fixtures/artifacts/FixtureFactory.bin-runtime")),
    ("FactoryChild", include_str!("../../../fixtures/artifacts/FactoryChild.bin-runtime")),
    ("FixtureNested", include_str!("../../../fixtures/artifacts/FixtureNested.bin-runtime")),
    ("FixtureErc2309", include_str!("../../../fixtures/artifacts/FixtureErc2309.bin-runtime")),
    ("EntryPoint", include_str!("../../../fixtures/artifacts/EntryPoint.bin-runtime")),
];

/// keccak256 of the official artifact's deployed bytecode, used to verify that
/// the contract deployed on the node is really that artifact.
pub fn load_runtime_hash(name: &str) -> Result<Option<B256>> {
    let (_, runtime) = RUNTIME_HASHES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or_else(|| anyhow!("runtime bytecode for {name} is not embedded"))?;
    let code = runtime.trim();
    let code = code.strip_prefix("0x").unwrap_or(code);
    if code.is_empty() {
        return Ok(None);
    }
    let bytes = hex_decode(code)?;
    Ok(Some(keccak256(&bytes)))
}

/// Result of comparing deployed bytecode with an artifact.
#[derive(Debug, Clone, PartialEq)]
pub enum BytecodeMatch {
    /// Byte for byte identical.
    Full,
    /// Identical except for embedded addresses (immutable values). The windows
    /// are recorded so the match is exact about what it ignored.
    Immutable { windows: Vec<(usize, usize)> },
    /// Different outside the recorded windows.
    Mismatch { differing: usize },
}

impl BytecodeMatch {
    pub fn is_match(&self) -> bool {
        matches!(self, BytecodeMatch::Full | BytecodeMatch::Immutable { .. })
    }
}

/// Compare deployed bytecode with the artifact runtime. A difference is only
/// tolerated when it is confined to a 20-byte window of at least 8 bytes, which
/// is what an embedded address (a Solidity immutable) looks like.
pub fn compare_runtime(name: &str, onchain: &[u8]) -> Result<BytecodeMatch> {
    let (_, runtime) = RUNTIME_HASHES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or_else(|| anyhow!("runtime bytecode for {name} is not embedded"))?;
    let code = runtime.trim();
    let code = code.strip_prefix("0x").unwrap_or(code);
    let artifact = hex_decode(code)?;
    if artifact == onchain {
        return Ok(BytecodeMatch::Full);
    }
    if artifact.len() != onchain.len() {
        return Ok(BytecodeMatch::Mismatch {
            differing: artifact.len().abs_diff(onchain.len()),
        });
    }
    let diffs: Vec<usize> = artifact
        .iter()
        .zip(onchain.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i)
        .collect();
    let mut windows = Vec::new();
    let mut i = 0;
    while i < diffs.len() {
        let start = diffs[i];
        let mut count = 0;
        let mut j = i;
        while j < diffs.len() && diffs[j] < start + 20 {
            count += 1;
            j += 1;
        }
        if count < 8 {
            return Ok(BytecodeMatch::Mismatch { differing: diffs.len() });
        }
        windows.push((start, count));
        i = j;
    }
    if windows.len() > 4 {
        return Ok(BytecodeMatch::Mismatch { differing: diffs.len() });
    }
    Ok(BytecodeMatch::Immutable { windows })
}

pub fn load_artifact(name: &str) -> Result<Artifact> {
    let (_, abi, bin) = ARTIFACTS
        .iter()
        .find(|(n, _, _)| *n == name)
        .ok_or_else(|| anyhow!("artifact {name} is not embedded"))?;
    let abi: Value = serde_json::from_str(abi).with_context(|| format!("parsing {name}.abi"))?;
    let code = bin.trim();
    let code = code.strip_prefix("0x").unwrap_or(code);
    let bytecode = crate::abi::hex_decode(code)?;
    Ok(Artifact { name: name.to_string(), abi, bytecode })
}

impl Artifact {
    /// An overloaded name is resolved by argument count, never by picking the
    /// longest overload: encoding a 3-argument call with a 4-argument
    /// signature silently targets a different function.
    pub fn function(&self, name: &str, arity: usize) -> Result<Value> {
        self.abi
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| {
                item.get("type").and_then(|t| t.as_str()) == Some("function")
                    && item.get("name").and_then(|n| n.as_str()) == Some(name)
            })
            .find(|item| {
                item.get("inputs")
                    .and_then(|i| i.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0)
                    == arity
            })
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "function {name}/{arity} is not in the {} ABI",
                    self.name
                )
            })
    }

    pub fn signature(&self, name: &str, arity: usize) -> Result<String> {
        let f = self.function(name, arity)?;
        let inputs = f
            .get("inputs")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        let types: Vec<String> = inputs
            .iter()
            .map(|i| {
                i.get("type")
                    .and_then(|t| t.as_str())
                    .unwrap_or("uint256")
                    .to_string()
            })
            .collect();
        Ok(format!("{name}({})", types.join(",")))
    }

    pub fn signature_arity(&self, name: &str, arity: usize) -> Result<String> {
        self.signature(name, arity)
    }

    pub fn selector(&self, name: &str, arity: usize) -> Result<[u8; 4]> {
        let sig = self.signature(name, arity)?;
        let h = keccak256(sig.as_bytes());
        Ok([h[0], h[1], h[2], h[3]])
    }
}

pub fn encode_call(artifact: &Artifact, name: &str, args: &[Arg]) -> Result<Vec<u8>> {
    let selector = artifact.selector(name, args.len())?;
    let mut out = selector.to_vec();
    out.extend(encode_tuple(args)?);
    Ok(out)
}

pub fn encode_constructor(artifact: &Artifact, args: &[Arg]) -> Result<Vec<u8>> {
    let mut out = artifact.bytecode.clone();
    out.extend(encode_tuple(args)?);
    Ok(out)
}

fn static_word(arg: &Arg) -> Option<[u8; 32]> {
    match arg {
        Arg::Addr(a) => {
            let mut w = [0u8; 32];
            w[12..].copy_from_slice(a.as_slice());
            Some(w)
        }
        Arg::U256(v) => Some(v.to_be_bytes::<32>()),
        Arg::U64(v) => Some(U256::from(*v).to_be_bytes::<32>()),
        Arg::Bytes32(b) => Some(b.0),
        Arg::Bool(b) => Some(U256::from(u8::from(*b)).to_be_bytes::<32>()),
        _ => None,
    }
}

pub fn encode_tuple(args: &[Arg]) -> Result<Vec<u8>> {
    let head_len = args.len() * 32;
    let mut head = Vec::with_capacity(head_len);
    let mut tail: Vec<u8> = Vec::new();

    for arg in args {
        if let Some(word) = static_word(arg) {
            head.extend_from_slice(&word);
            continue;
        }
        let offset = head_len + tail.len();
        head.extend_from_slice(&U256::from(offset).to_be_bytes::<32>());
        match arg {
            Arg::Str(s) => {
                let bytes = s.as_bytes();
                tail.extend_from_slice(&U256::from(bytes.len()).to_be_bytes::<32>());
                tail.extend_from_slice(bytes);
                let rem = bytes.len() % 32;
                if rem != 0 {
                    tail.extend(std::iter::repeat(0u8).take(32 - rem));
                }
            }
            Arg::Bytes(b) => {
                tail.extend_from_slice(&U256::from(b.len()).to_be_bytes::<32>());
                tail.extend_from_slice(b);
                let rem = b.len() % 32;
                if rem != 0 {
                    tail.extend(std::iter::repeat(0u8).take(32 - rem));
                }
            }
            Arg::U256Vec(items) => {
                tail.extend_from_slice(&U256::from(items.len()).to_be_bytes::<32>());
                for item in items {
                    tail.extend_from_slice(&item.to_be_bytes::<32>());
                }
            }
            _ => bail!("argument cannot be encoded as a dynamic value"),
        }
    }
    head.extend_from_slice(&tail);
    Ok(head)
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>> {
    explorer_core::util::hex::decode(s).map_err(|e| anyhow!(e))
}

pub fn addr_json(a: Address) -> Value {
    Value::String(a.to_checksum(None))
}

pub fn parse_addr(s: &str) -> Result<Address> {
    explorer_core::util::parse_address(s).ok_or_else(|| anyhow!("bad address {s}"))
}

pub fn sig_json(artifact: &Artifact, name: &str, arity: usize) -> Value {
    match artifact.signature(name, arity) {
        Ok(sig) => {
            let h = keccak256(sig.as_bytes());
            json!({
                "name": name,
                "signature": sig,
                "selector": format!("0x{}", explorer_core::util::hex::encode(&h[..4])),
            })
        }
        Err(_) => Value::Null,
    }
}
