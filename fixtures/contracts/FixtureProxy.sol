// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// Minimal EIP-1967 proxy. Every call is delegated to the implementation
/// address stored in the canonical EIP-1967 implementation slot. The
/// implementation is fixed at construction; upgrades and an admin are
/// deliberately not exercised, so the fixture stays a pure delegation target.
contract FixtureProxy {
    bytes32 private constant IMPLEMENTATION_SLOT =
        0x360894a13ba1a3210667c828492db98dca3e2076cc3735a920a3ca505d382bbc;

    constructor(address implementation) {
        assembly {
            // The address is stored right-aligned in the slot, which is what
            // EIP-1967 (and the explorer's slot reader) expect.
            sstore(IMPLEMENTATION_SLOT, implementation)
        }
    }

    fallback() external payable {
        assembly {
            let impl := sload(IMPLEMENTATION_SLOT)
            calldatacopy(0, 0, calldatasize())
            let result := delegatecall(gas(), impl, 0, calldatasize(), 0, 0)
            returndatacopy(0, 0, returndatasize())
            switch result
            case 0 {
                revert(0, returndatasize())
            }
            default {
                return(0, returndatasize())
            }
        }
    }
}

/// The implementation the fixture proxy points at. Its ABI is the ABI a
/// caller of the proxy is actually interacting with, because every call is
/// delegated here.
contract FixtureImplementation {
    uint256 public value;

    event ValueChanged(uint256 previous, uint256 next);

    function setValue(uint256 newValue) external {
        uint256 previous = value;
        value = newValue;
        emit ValueChanged(previous, newValue);
    }
}