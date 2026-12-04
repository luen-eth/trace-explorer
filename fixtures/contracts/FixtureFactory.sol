// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// Deployed by FactoryChild to exercise a factory-of-a-factory.
contract FactoryGrandchild {
    address public parent;
    string public label;

    constructor(string memory label_) {
        parent = msg.sender;
        label = label_;
    }
}

/// Child contract used by the factory to exercise CREATE, CREATE2, nested
/// factories and constructor reverts.
contract FactoryChild {
    address public factory;
    uint256 public value;
    string public label;

    constructor(string memory label_) payable {
        factory = msg.sender;
        value = msg.value;
        label = label_;
        if (keccak256(bytes(label_)) == keccak256(bytes("revert"))) {
            revert("child constructor reverted");
        }
    }

    function deployGrandchild(string calldata label_) external returns (address) {
        FactoryGrandchild child = new FactoryGrandchild(label_);
        return address(child);
    }

    function deployGrandchild2(bytes32 salt, string calldata label_) external returns (address) {
        FactoryGrandchild child = new FactoryGrandchild{salt: salt}(label_);
        return address(child);
    }
}

contract FixtureFactory {
    address public last;
    uint256 public count;

    event Deployed(address indexed child, address indexed creator, uint256 value, bool viaCreate2);

    function create(string calldata label) external payable returns (address child) {
        FactoryChild c = new FactoryChild{value: msg.value}(label);
        child = address(c);
        last = child;
        count += 1;
        emit Deployed(child, msg.sender, msg.value, false);
    }

    function create2(string calldata label, bytes32 salt) external payable returns (address child) {
        FactoryChild c = new FactoryChild{salt: salt, value: msg.value}(label);
        child = address(c);
        last = child;
        count += 1;
        emit Deployed(child, msg.sender, msg.value, true);
    }

    function createReverting() external payable returns (address) {
        FactoryChild c = new FactoryChild("revert");
        return address(c);
    }

    /// Calls createReverting through an external self-call so the revert is
    /// caught: the outer transaction succeeds while the inner creation fails
    /// and is rolled back.
    function createCaught() external returns (bool) {
        try this.createReverting() returns (address) {
            return true;
        } catch {
            return false;
        }
    }
}
