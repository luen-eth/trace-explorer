//! Proxy detection. Only metadata the chain actually exposes is used:
//! deployed bytecode and storage slots. Nothing is inferred from a name.

use alloy_primitives::{keccak256, Address, B256, U256};

use crate::decode::signatures::selector_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    /// EIP-1967 implementation slot.
    Eip1967,
    /// EIP-1967 beacon slot.
    Beacon,
    /// EIP-1167 minimal proxy / clone.
    Eip1167,
}

impl ProxyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProxyKind::Eip1967 => "eip1967",
            ProxyKind::Beacon => "beacon",
            ProxyKind::Eip1167 => "eip1167",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProxyProbe {
    pub kind: ProxyKind,
    pub implementation: Option<Address>,
    pub beacon: Option<Address>,
    pub admin: Option<Address>,
    /// `proxiableUUID()` selector appears in the implementation bytecode: a
    /// UUPS candidate. This is a signal, not proof.
    pub uups_candidate: bool,
}

/// EIP-1967 slots are `keccak256(label) - 1`.
pub fn eip1967_slot(label: &str) -> B256 {
    let h = U256::from_be_slice(keccak256(label.as_bytes()).as_slice());
    let slot = h.wrapping_sub(U256::from(1u8));
    B256::from(slot.to_be_bytes::<32>())
}

pub fn implementation_slot() -> B256 {
    eip1967_slot("eip1967.proxy.implementation")
}

pub fn admin_slot() -> B256 {
    eip1967_slot("eip1967.proxy.admin")
}

pub fn beacon_slot() -> B256 {
    eip1967_slot("eip1967.proxy.beacon")
}

/// Read the 20-byte address stored in a 32-byte slot value.
fn slot_address(value: &B256) -> Option<Address> {
    let bytes = value.0;
    if bytes[..12].iter().any(|b| *b != 0) {
        return None;
    }
    if bytes[12..].iter().all(|b| *b == 0) {
        return None;
    }
    Some(Address::from_slice(&bytes[12..]))
}

/// EIP-1167 minimal proxy: `363d3d373d3d3d363d73 <address> 5af43d82803e903d91602b57fd5bf3`
/// and the PUSH0 variant used by newer toolchains.
pub fn minimal_proxy_target(code: &[u8]) -> Option<Address> {
    const PREFIXES: [&[u8]; 2] = [
        &[0x36, 0x3d, 0x3d, 0x37, 0x3d, 0x3d, 0x3d, 0x36, 0x3d, 0x73],
        &[0x36, 0x5f, 0x5f, 0x37, 0x5f, 0x5f, 0x36, 0x5f, 0x73],
    ];
    for prefix in PREFIXES {
        if code.len() >= prefix.len() + 20 + 4 && code.starts_with(prefix) {
            let suffix_start = prefix.len() + 20;
            let suffix = &code[suffix_start..];
            if suffix.starts_with(&[0x5a, 0xf4, 0x3d]) {
                let addr = Address::from_slice(&code[prefix.len()..suffix_start]);
                if addr.0.iter().any(|b| *b != 0) {
                    return Some(addr);
                }
            }
        }
    }
    None
}

/// True when the deployed code contains the `proxiableUUID()` selector. It is
/// used to label a UUPS candidate next to the EIP-1967 slot detection.
pub fn has_proxiable_uuid(code: &[u8]) -> bool {
    let sel = selector_of("proxiableUUID()");
    code.windows(4).any(|w| w == sel)
}

/// Detect a proxy from deployed code plus a storage reader. The reader returns
/// the raw 32-byte slot value, or None when the node could not read it.
pub fn detect<F>(code: &[u8], read_slot: F) -> Option<ProxyProbe>
where
    F: Fn(&B256) -> Option<B256>,
{
    detect_with(
        code,
        read_slot(&implementation_slot()),
        read_slot(&beacon_slot()),
        read_slot(&admin_slot()),
    )
}

/// The same detection with slot values already read over RPC.
pub fn detect_with(
    code: &[u8],
    impl_value: Option<B256>,
    beacon_value: Option<B256>,
    admin_value: Option<B256>,
) -> Option<ProxyProbe> {
    if let Some(target) = minimal_proxy_target(code) {
        return Some(ProxyProbe {
            kind: ProxyKind::Eip1167,
            implementation: Some(target),
            beacon: None,
            admin: None,
            uups_candidate: false,
        });
    }

    let admin = admin_value.and_then(|v| slot_address(&v));

    if let Some(beacon) = beacon_value.as_ref().and_then(slot_address) {
        return Some(ProxyProbe {
            kind: ProxyKind::Beacon,
            implementation: None,
            beacon: Some(beacon),
            admin,
            uups_candidate: false,
        });
    }

    if let Some(implementation) = impl_value.as_ref().and_then(slot_address) {
        return Some(ProxyProbe {
            kind: ProxyKind::Eip1967,
            implementation: Some(implementation),
            beacon: None,
            admin,
            uups_candidate: has_proxiable_uuid(code),
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eip1967_slots_are_derived_from_keccak_minus_one() {
        // Published EIP-1967 implementation slot.
        assert_eq!(
            hex_of(implementation_slot()),
            "0x360894a13ba1a3210667c828492db98dca3e2076cc3735a920a3ca505d382bbc"
        );
        assert_eq!(
            hex_of(admin_slot()),
            "0xb53127684a568b3173ae13b9f8a6016e243e63b6e8ee1178d6a717850b5d6103"
        );
        assert_eq!(
            hex_of(beacon_slot()),
            "0xa3f0ad74e5423aebfd80d3ef4346578335a9a72aeaee59ff6cb3582b35133d50"
        );
    }

    fn hex_of(b: B256) -> String {
        format!("0x{}", crate::util::hex::encode(b.as_slice()))
    }

    #[test]
    fn detects_minimal_proxy() {
        let target = "0xf023e96f1e0def0ea9cfc1b70562544b58458388";
        let mut code = vec![0x36, 0x3d, 0x3d, 0x37, 0x3d, 0x3d, 0x3d, 0x36, 0x3d, 0x73];
        code.extend(crate::util::hex::decode(target.strip_prefix("0x").unwrap()).unwrap());
        code.extend([0x5a, 0xf4, 0x3d, 0x82, 0x80, 0x3e, 0x90, 0x3d, 0x91, 0x60, 0x2b, 0x57, 0xfd, 0x5b, 0xf3]);
        assert_eq!(
            minimal_proxy_target(&code).map(|a| a.to_checksum(None)),
            Some(crate::util::parse_address(target).unwrap().to_checksum(None))
        );
    }

    #[test]
    fn detects_1967_implementation_from_storage() {
        let impl_addr = crate::util::parse_address("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0").unwrap();
        let mut slot = [0u8; 32];
        slot[12..].copy_from_slice(impl_addr.as_slice());
        let probe = detect(&[0x60, 0x80], |s| {
            if *s == implementation_slot() {
                Some(B256::from(slot))
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!(probe.kind, ProxyKind::Eip1967);
        assert_eq!(probe.implementation, Some(impl_addr));
    }

    #[test]
    fn plain_contract_is_not_a_proxy() {
        assert!(detect(&[0x60, 0x80, 0x60, 0x40], |_| None).is_none());
    }
}
