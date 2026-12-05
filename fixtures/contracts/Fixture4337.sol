// SPDX-License-Identifier: GPL-3.0
pragma solidity ^0.8.23;

/// The packed user-operation shape of the official EntryPoint v0.7.0. It must
/// mirror the interface exactly: the entry point ABI-decodes the account's
/// validateUserOp argument against this layout.
struct PackedUserOperation {
    address sender;
    uint256 nonce;
    bytes initCode;
    bytes callData;
    bytes32 accountGasLimits;
    uint256 preVerificationGas;
    bytes32 gasFees;
    bytes paymasterAndData;
    bytes signature;
}

interface IEntryPointView {
    function balanceOf(address account) external view returns (uint256);
}

/// A minimal ERC-4337 account for the fixture chain. validateUserOp accepts a
/// 65-byte signature over the userOpHash that recovers to the owner and pays
/// any missing prefund from the account's own balance. The entry point then
/// executes callData against the account, so the operation really runs on
/// chain — this is not a simulation.
contract FixtureAccount {
    address public owner;
    IEntryPointView public immutable entryPoint;

    error BadSignature();
    error PrefundFailed();
    error NotAllowed();

    constructor(address entryPoint_) {
        owner = msg.sender;
        entryPoint = IEntryPointView(entryPoint_);
    }

    function validateUserOp(
        PackedUserOperation calldata userOp,
        bytes32 userOpHash,
        uint256 missingAccountFunds
    ) external returns (uint256) {
        require(msg.sender == address(entryPoint), "AA: only the entry point");
        bytes memory sig = userOp.signature;
        if (sig.length != 65) revert BadSignature();
        bytes32 r;
        bytes32 s;
        uint8 v;
        assembly {
            // A memory bytes value points at its length word; the data starts
            // one word later. Only memory semantics are used here on purpose.
            let dataPtr := add(sig, 32)
            r := mload(dataPtr)
            s := mload(add(dataPtr, 32))
            v := shr(248, mload(add(dataPtr, 64)))
        }
        if (v < 27) {
            v += 27;
        }
        if (ecrecover(userOpHash, v, r, s) != owner) revert BadSignature();
        if (missingAccountFunds > 0) {
            (bool ok, ) = address(entryPoint).call{value: missingAccountFunds}("");
            if (!ok) revert PrefundFailed();
        }
        // validationData 0: valid signature, no time range, no aggregator.
        return 0;
    }

    /// Executed by the entry point as the user operation's callData. Gated to
    /// the entry point and the owner so the account is not a public delegate.
    function executeCall(address target, uint256 value, bytes calldata data)
        external
        returns (bool)
    {
        if (msg.sender != address(entryPoint) && msg.sender != owner) {
            revert NotAllowed();
        }
        (bool ok, ) = target.call{value: value}(data);
        require(ok, "AA: inner call failed");
        return ok;
    }

    receive() external payable {}
}

/// Deliberately emits the exact UserOperationEvent topic from a contract that
/// is not a registered entry point. The explorer must keep such a lookalike
/// undecoded: an event shape alone never makes a UserOperation.
contract Fixture4337Lookalike {
    event UserOperationEvent(
        bytes32 userOpHash,
        address sender,
        address paymaster,
        uint256 nonce,
        bool success,
        uint256 actualGasCost,
        uint256 actualGasUsed
    );

    function emitLookalike(bytes32 userOpHash, address sender) external {
        emit UserOperationEvent(userOpHash, sender, address(0), 0, true, 1000, 900);
    }
}