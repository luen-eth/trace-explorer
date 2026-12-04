// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// Exercises nested calls, revert/commit combinations, delegatecall,
/// staticcall, precompiles and the three revert encodings.
contract FixtureNested {
    error CustomFailure(address caller, uint256 code);

    uint256 public counter;
    address public lastCaller;
    uint256 public lastValue;

    event NestedStep(uint256 depth, address caller, uint256 value);

    function ok(uint256 amount) external payable returns (uint256) {
        counter += amount;
        lastCaller = msg.sender;
        lastValue = msg.value;
        emit NestedStep(1, msg.sender, msg.value);
        return counter;
    }

    function nestedOk(uint256 depth) external payable returns (uint256) {
        emit NestedStep(depth, msg.sender, msg.value);
        if (depth > 1) {
            FixtureNested(address(this)).nestedOk{value: 0}(depth - 1);
        }
        return depth;
    }

    /// The inner call reverts; the outer frame catches it and succeeds.
    function innerRevertCaught() external returns (bool) {
        try FixtureNested(address(this)).alwaysReverts() returns (uint256) {
            return true;
        } catch {
            counter += 1;
            return false;
        }
    }

    /// The inner call succeeds; the outer frame then reverts, so the inner
    /// effect is rolled back even though the inner call itself succeeded.
    function outerRevertAfterSuccess() external {
        FixtureNested(address(this)).ok(5);
        revert("outer reverted after inner success");
    }

    function alwaysReverts() external pure returns (uint256) {
        revert("inner revert");
    }

    function requireString() external pure {
        require(false, "require with a reason");
    }

    function panicUnderflow() external pure returns (uint256) {
        uint256 x = 0;
        return x - 1;
    }

    function panicDivision() external pure returns (uint256) {
        uint256 x = 1;
        uint256 y = 0;
        return x / y;
    }

    function customError() external view {
        revert CustomFailure(msg.sender, counter);
    }

    function emptyRevert() external pure {
        assembly {
            revert(0, 0)
        }
    }

    function delegateTo(address target, bytes calldata data) external returns (bytes memory) {
        (bool ok, bytes memory out) = target.delegatecall(data);
        require(ok, "delegatecall failed");
        return out;
    }

    function staticTo(address target) external view returns (uint256) {
        (bool ok, bytes memory out) = target.staticcall(
            abi.encodeWithSignature("counter()")
        );
        require(ok, "staticcall failed");
        return abi.decode(out, (uint256));
    }

    function precompileSha256(bytes calldata data) external view returns (bytes32) {
        (bool ok, bytes memory out) = address(0x02).staticcall(data);
        require(ok, "precompile failed");
        return abi.decode(out, (bytes32));
    }

    function precompileEcrecover(bytes32 h, uint8 v, bytes32 r, bytes32 s)
        external
        pure
        returns (address)
    {
        return ecrecover(h, v, r, s);
    }

    /// A simple call that carries value into a callee which keeps it.
    function sendValue(address payable to) external payable {
        (bool ok, ) = to.call{value: msg.value}("");
        require(ok, "send failed");
    }
}
