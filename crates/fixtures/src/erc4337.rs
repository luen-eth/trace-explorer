//! ERC-4337 helpers for the fixture chain: the PackedUserOperation encoding
//! of the official EntryPoint v0.7.0 and signing of the userOpHash.
//!
//! The tool still holds no user keys: transactions go through the node's
//! unlocked accounts (`eth_sendTransaction`). The one constant below is the
//! publicly documented Anvil dev key #0 — a published test vector from the
//! anvil/hardhat tooling docs — and exists only so the fixture can sign a
//! user operation the way a real 4337 user signs one off chain.

use alloy_primitives::{keccak256, Address, B256, U256};
use anyhow::{bail, Context, Result};
use k256::ecdsa::{signature::hazmat::PrehashSigner, SigningKey, VerifyingKey};
use k256::elliptic_curve::generic_array::GenericArray;

/// Anvil dev account #0's private key (public test vector, not a secret).
pub const ANVIL_DEV_KEY_0: [u8; 32] = [
    0xac, 0x09, 0x74, 0xbe, 0xc3, 0x9a, 0x17, 0xe3, 0x6b, 0xa4, 0xa6, 0xb4, 0xd2, 0x38, 0xff,
    0x94, 0x4b, 0xac, 0xb4, 0x78, 0xcb, 0xed, 0x5e, 0xfc, 0xae, 0x78, 0x4d, 0x7b, 0xf4, 0xf2,
    0xff, 0x80,
];

/// PackedUserOperation as the official EntryPoint v0.7.0 defines it; field
/// order and types must mirror contracts/interfaces/PackedUserOperation.sol.
#[derive(Clone)]
pub struct PackedUserOp {
    pub sender: Address,
    pub nonce: U256,
    pub init_code: Vec<u8>,
    pub call_data: Vec<u8>,
    /// Upper 128 bits verificationGasLimit, lower 128 bits callGasLimit.
    pub account_gas_limits: B256,
    pub pre_verification_gas: U256,
    /// Upper 128 bits maxPriorityFeePerGas, lower 128 bits maxFeePerGas.
    pub gas_fees: B256,
    pub paymaster_and_data: Vec<u8>,
    pub signature: Vec<u8>,
}

/// Packs two uint128-range values into one bytes32: high in the upper half.
pub fn pack_uints(high: U256, low: U256) -> B256 {
    let mut out = [0u8; 32];
    out[..16].copy_from_slice(&high.to_be_bytes::<32>()[16..]);
    out[16..].copy_from_slice(&low.to_be_bytes::<32>()[16..]);
    B256::from(out)
}

fn addr_word(a: Address) -> [u8; 32] {
    let mut w = [0u8; 32];
    w[12..].copy_from_slice(a.as_slice());
    w
}

fn dyn_bytes(b: &[u8]) -> Vec<u8> {
    let mut out = U256::from(b.len()).to_be_bytes::<32>().to_vec();
    out.extend_from_slice(b);
    let rem = b.len() % 32;
    if rem != 0 {
        out.extend(std::iter::repeat(0u8).take(32 - rem));
    }
    out
}

impl PackedUserOp {
    /// ABI tuple encoding of the struct: statics inline, dynamic bytes as
    /// length-prefixed tails whose offsets run from the start of the encoding.
    pub fn encode(&self) -> Vec<u8> {
        let head_len = 9 * 32;
        let mut head = Vec::with_capacity(head_len);
        let mut tail: Vec<u8> = Vec::new();
        head.extend(addr_word(self.sender));
        head.extend(self.nonce.to_be_bytes::<32>());
        head.extend(U256::from(head_len + tail.len()).to_be_bytes::<32>());
        tail.extend(dyn_bytes(&self.init_code));
        head.extend(U256::from(head_len + tail.len()).to_be_bytes::<32>());
        tail.extend(dyn_bytes(&self.call_data));
        head.extend(self.account_gas_limits.0);
        head.extend(self.pre_verification_gas.to_be_bytes::<32>());
        head.extend(self.gas_fees.0);
        head.extend(U256::from(head_len + tail.len()).to_be_bytes::<32>());
        tail.extend(dyn_bytes(&self.paymaster_and_data));
        head.extend(U256::from(head_len + tail.len()).to_be_bytes::<32>());
        tail.extend(dyn_bytes(&self.signature));
        head.extend(tail);
        head
    }
}

/// `handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)`
pub fn handle_ops_calldata(ops: &[PackedUserOp], beneficiary: Address) -> Vec<u8> {
    let selector = explorer_core::decode::signatures::selector_of(
        "handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)",
    );
    let mut out = selector.to_vec();
    // Head: offset of the ops array (64), then the beneficiary.
    out.extend(U256::from(64u64).to_be_bytes::<32>());
    out.extend(addr_word(beneficiary));
    // Array: length, one offset word per element (relative to the first
    // offset word), then the struct encodings.
    let structs: Vec<Vec<u8>> = ops.iter().map(PackedUserOp::encode).collect();
    out.extend(U256::from(ops.len() as u64).to_be_bytes::<32>());
    let mut off = 32u64 * structs.len() as u64;
    for s in &structs {
        out.extend(U256::from(off).to_be_bytes::<32>());
        off += s.len() as u64;
    }
    for s in &structs {
        out.extend_from_slice(s);
    }
    out
}

/// `getUserOpHash((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes))`
/// The struct carries dynamic bytes fields, so it is a dynamic tuple: the
/// argument head holds an offset (0x20) to the tuple encoding instead of the
/// tuple inline.
pub fn get_user_op_hash_calldata(op: &PackedUserOp) -> Vec<u8> {
    let selector = explorer_core::decode::signatures::selector_of(
        "getUserOpHash((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes))",
    );
    let mut out = selector.to_vec();
    out.extend(U256::from(32u64).to_be_bytes::<32>());
    out.extend(op.encode());
    out
}

/// The address a private key controls.
pub fn key_address(key: &[u8; 32]) -> Result<Address> {
    let sk = SigningKey::from_bytes(GenericArray::from_slice(key))
        .context("reading the signing key")?;
    Ok(public_key_address(&sk.verifying_key()))
}

fn public_key_address(vk: &VerifyingKey) -> Address {
    let point = vk.to_encoded_point(false);
    let bytes = point.as_bytes();
    let h = keccak256(&bytes[1..]);
    Address::from_slice(&h[12..])
}

/// Signs the userOpHash with the given key and returns the 65-byte r||s||v
/// encoding (v = 27/28) that an account's ecrecover check expects. The
/// recovery id is settled by verifying the recovered address equals the
/// expected owner, so a wrong key fails loudly instead of yielding a
/// plausible-looking but invalid signature.
pub fn sign_user_op_hash(key: &[u8; 32], hash: &B256, owner: Address) -> Result<Vec<u8>> {
    let sk = SigningKey::from_bytes(GenericArray::from_slice(key))
        .context("reading the signing key")?;
    let (sig, _recid) = sk
        .sign_prehash(hash.as_slice())
        .context("signing the userOpHash")?;
    let sig_bytes = sig.to_bytes();
    for recid_byte in 0u8..=1 {
        let recid = k256::ecdsa::RecoveryId::try_from(recid_byte)
            .with_context(|| format!("recovery id {recid_byte}"))?;
        let vk = VerifyingKey::recover_from_prehash(hash.as_slice(), &sig, recid)
            .with_context(|| format!("recovering with recid {recid_byte}"))?;
        if public_key_address(&vk) == owner {
            let mut out = sig_bytes.as_slice().to_vec();
            out.push(27 + recid_byte);
            return Ok(out);
        }
    }
    bail!("the key does not recover to the expected owner {owner}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_match_the_official_entry_point_abi() {
        // Reference values from `cast sig` against the committed EntryPoint v0.7.0 ABI.
        assert_eq!(
            explorer_core::decode::signatures::selector_of(
                "getUserOpHash((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes))"
            ),
            [0x22, 0xcd, 0xde, 0x4c]
        );
        assert_eq!(
            explorer_core::decode::signatures::selector_of(
                "handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)"
            ),
            [0x76, 0x5e, 0x82, 0x7f]
        );
    }

    #[test]
    fn all_empty_user_op_matches_the_reference_calldata() {
        // The reference encoding was produced independently (hand-built per
        // the ABI spec) and accepted by the live EntryPoint's getUserOpHash.
        let op = PackedUserOp {
            sender: Address::ZERO,
            nonce: U256::ZERO,
            init_code: Vec::new(),
            call_data: Vec::new(),
            account_gas_limits: B256::ZERO,
            pre_verification_gas: U256::ZERO,
            gas_fees: B256::ZERO,
            paymaster_and_data: Vec::new(),
            signature: Vec::new(),
        };
        let calldata = get_user_op_hash_calldata(&op);
        let expected = concat!(
            "22cdde4c",
            // The dynamic tuple sits behind an offset word in the head.
            "0000000000000000000000000000000000000000000000000000000000000020",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000120",
            "0000000000000000000000000000000000000000000000000000000000000140",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000160",
            "0000000000000000000000000000000000000000000000000000000000000180",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        let got = explorer_core::util::hex::encode(&calldata);
        assert_eq!(got, expected);
    }

    #[test]
    fn handle_ops_single_zero_op_matches_the_reference_calldata() {
        // Reference from `cast calldata` against the committed ABI: one
        // all-empty operation, beneficiary 0x…01.
        let op = PackedUserOp {
            sender: Address::ZERO,
            nonce: U256::ZERO,
            init_code: Vec::new(),
            call_data: Vec::new(),
            account_gas_limits: B256::ZERO,
            pre_verification_gas: U256::ZERO,
            gas_fees: B256::ZERO,
            paymaster_and_data: Vec::new(),
            signature: Vec::new(),
        };
        let beneficiary = {
            let mut a = [0u8; 20];
            a[19] = 1;
            alloy_primitives::Address::from(a)
        };
        let calldata = handle_ops_calldata(&[op], beneficiary);
        let expected = concat!(
            "765e827f",
            "0000000000000000000000000000000000000000000000000000000000000040",
            "0000000000000000000000000000000000000000000000000000000000000001",
            "0000000000000000000000000000000000000000000000000000000000000001",
            "0000000000000000000000000000000000000000000000000000000000000020",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000120",
            "0000000000000000000000000000000000000000000000000000000000000140",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000160",
            "0000000000000000000000000000000000000000000000000000000000000180",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        let got = explorer_core::util::hex::encode(&calldata);
        assert_eq!(got, expected);
    }

    #[test]
    fn pack_uints_puts_high_in_the_upper_half() {
        let packed = pack_uints(U256::from(0x1111u64), U256::from(0x2222u64));
        assert_eq!(packed[14], 0x11);
        assert_eq!(packed[15], 0x11);
        assert_eq!(packed[30], 0x22);
        assert_eq!(packed[31], 0x22);
        for b in &packed[..14] {
            assert_eq!(*b, 0);
        }
    }

    #[test]
    fn dev_key_is_the_known_anvil_account_zero() {
        // Pins the fixture to the published Anvil account #0; if this ever
        // drifts, the userOp signature would target the wrong owner.
        let addr = key_address(&ANVIL_DEV_KEY_0).unwrap();
        assert_eq!(
            addr.to_checksum(None),
            "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
        );
    }

    #[test]
    fn signature_recovers_to_the_owner_and_is_65_bytes() {
        let owner = key_address(&ANVIL_DEV_KEY_0).unwrap();
        let hash = keccak256(b"user op hash for the test");
        let sig = sign_user_op_hash(&ANVIL_DEV_KEY_0, &hash, owner).unwrap();
        assert_eq!(sig.len(), 65);
        assert!((27..=28).contains(&sig[64]), "v must be 27 or 28");
    }

    #[test]
    fn signing_with_the_wrong_key_fails_loudly() {
        let owner = key_address(&ANVIL_DEV_KEY_0).unwrap();
        let hash = keccak256(b"another hash");
        // Anvil dev key #1: a valid key, but not the owner.
        let other = [
            0x59, 0xc2, 0x9a, 0xa1, 0x3d, 0xe2, 0x7a, 0xa6, 0x5c, 0x7e, 0x7b, 0x6a, 0x11, 0x4c,
            0xa1, 0xa3, 0x6d, 0x2a, 0x1a, 0x5f, 0x3a, 0x5c, 0x1d, 0x6e, 0x2b, 0x1c, 0x0f, 0x1e,
            0x2d, 0x3c, 0x4b, 0x5a,
        ];
        let err = sign_user_op_hash(&other, &hash, owner).unwrap_err();
        assert!(err.to_string().contains("does not recover"));
    }

    #[test]
    fn tuple_encoding_lays_out_statics_and_dynamic_offsets() {
        let op = PackedUserOp {
            sender: Address::from([0xAA; 20]),
            nonce: U256::from(7u64),
            init_code: vec![0x01, 0x02],
            call_data: vec![],
            account_gas_limits: B256::from([0x33; 32]),
            pre_verification_gas: U256::from(50_000u64),
            gas_fees: B256::from([0x44; 32]),
            paymaster_and_data: vec![0xff],
            signature: vec![],
        };
        let enc = op.encode();
        // 9 head words + tails.
        assert!(enc.len() >= 9 * 32);
        // sender is left-padded into the first word.
        assert_eq!(&enc[12..32], &[0xAA; 20]);
        assert_eq!(U256::from_be_slice(&enc[32..64]), U256::from(7u64));
        // initCode offset points at the first dynamic slot: head_len + 0.
        assert_eq!(U256::from_be_slice(&enc[64..96]), U256::from(288u64));
        // callData offset follows initCode's tail (32 len + 32 padded data).
        assert_eq!(U256::from_be_slice(&enc[96..128]), U256::from(288 + 64));
        // accountGasLimits and gasFees sit inline as full words.
        assert_eq!(&enc[128..160], &[0x33; 32]);
        assert_eq!(U256::from_be_slice(&enc[160..192]), U256::from(50_000u64));
        assert_eq!(&enc[192..224], &[0x44; 32]);
        // paymasterAndData offset: after initCode's and callData's tails;
        // callData is empty (32 len word only), signature comes last.
        assert_eq!(U256::from_be_slice(&enc[224..256]), U256::from(288 + 64 + 32));
        assert_eq!(U256::from_be_slice(&enc[256..288]), U256::from(288 + 64 + 32 + 32 + 32));
    }

    #[test]
    fn handle_ops_calldata_offsets_are_relative_to_the_first_offset_word() {
        let mk = |filler: u8| PackedUserOp {
            sender: Address::from([filler; 20]),
            nonce: U256::ZERO,
            init_code: Vec::new(),
            call_data: vec![filler],
            account_gas_limits: B256::ZERO,
            pre_verification_gas: U256::ZERO,
            gas_fees: B256::ZERO,
            paymaster_and_data: Vec::new(),
            signature: Vec::new(),
        };
        let beneficiary = Address::from([0xBB; 20]);
        let calldata = handle_ops_calldata(&[mk(1), mk(2)], beneficiary);
        let selector =
            explorer_core::decode::signatures::selector_of(
                "handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)",
            );
        assert_eq!(&calldata[..4], &selector);
        // Head: ops offset 64 (relative to the arguments, after the selector),
        // then the beneficiary word.
        assert_eq!(U256::from_be_slice(&calldata[4..36]), U256::from(64u64));
        assert_eq!(&calldata[48..68], &[0xBB; 20]);
        // The array lives at 4 + 64: length 2, then two offsets relative to
        // the first offset word.
        assert_eq!(U256::from_be_slice(&calldata[68..100]), U256::from(2u64));
        let off0 = U256::from_be_slice(&calldata[100..132]);
        let off1 = U256::from_be_slice(&calldata[132..164]);
        assert_eq!(off0, U256::from(64u64)); // 32 * 2 elements
        assert_eq!(off1 - off0, U256::from(mk(1).encode().len() as u64));
        // Struct 0 starts exactly at its offset, measured from the first
        // offset word; its sender word is right-aligned.
        let struct0 = &calldata[100 + 64..];
        assert_eq!(&struct0[12..32], &[0x01; 20]);
    }
}