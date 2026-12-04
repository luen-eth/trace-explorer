// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// Minimal ERC-721 with metadata, plus a constructor mint (which emits no
/// Transfer event, exactly like real collections) and a non-enumerable set.
contract FixtureErc721 {
    string public name;
    string public symbol;
    string private baseUri;

    mapping(uint256 => address) private owners;
    mapping(address => uint256) public balanceOf;
    mapping(uint256 => address) public getApproved;
    mapping(address => mapping(address => bool)) public isApprovedForAll;

    event Transfer(address indexed from, address indexed to, uint256 indexed tokenId);
    event Approval(address indexed owner, address indexed approved, uint256 indexed tokenId);
    event ApprovalForAll(address indexed owner, address indexed operator, bool approved);

    error NotOwner(address caller, address owner);
    error NotAuthorized(address caller, address owner);
    error NonexistentToken(uint256 tokenId);

    constructor(string memory name_, string memory symbol_, string memory baseUri_, uint256 constructorMints) {
        name = name_;
        symbol = symbol_;
        baseUri = baseUri_;
        // Constructor mints deliberately emit no event.
        for (uint256 i = 1; i <= constructorMints; i++) {
            owners[i] = msg.sender;
            balanceOf[msg.sender] += 1;
        }
    }

    function supportsInterface(bytes4 id) external pure returns (bool) {
        return id == 0x01ffc9a7 || id == 0x80ac58cd || id == 0x5b5e139f;
    }

    function ownerOf(uint256 tokenId) public view returns (address) {
        address owner = owners[tokenId];
        if (owner == address(0)) revert NonexistentToken(tokenId);
        return owner;
    }

    function tokenURI(uint256 tokenId) external view returns (string memory) {
        if (owners[tokenId] == address(0)) revert NonexistentToken(tokenId);
        if (tokenId == 1) {
            // A data URI keeps the fixture self-contained and lets the
            // explorer show a fetched, untrusted metadata document.
            return "data:application/json;base64,eyJuYW1lIjogIkZpeHR1cmUgIzEgPGltZyBzcmM9eCBvbmVycm9yPWFsZXJ0KDEpPiIsICJkZXNjcmlwdGlvbiI6ICJVbnRydXN0ZWQgbWV0YWRhdGEgcmVuZGVyZWQgYXMgdGV4dCwgbmV2ZXIgYXMgSFRNTC4iLCAiaW1hZ2UiOiAiaXBmczovL2ZpeHR1cmUtaW1hZ2UvMS5wbmciLCAiYXR0cmlidXRlcyI6IFt7InRyYWl0X3R5cGUiOiAia2luZCIsICJ2YWx1ZSI6ICJmaXh0dXJlIn0sIHsidHJhaXRfdHlwZSI6ICJpZCIsICJ2YWx1ZSI6IDF9XX0=";
        }
        return string.concat(baseUri, _toString(tokenId));
    }

    function mint(address to, uint256 tokenId) external {
        require(owners[tokenId] == address(0), "already minted");
        owners[tokenId] = to;
        balanceOf[to] += 1;
        emit Transfer(address(0), to, tokenId);
    }

    function burn(uint256 tokenId) external {
        address owner = owners[tokenId];
        if (owner != msg.sender) revert NotOwner(msg.sender, owner);
        owners[tokenId] = address(0);
        balanceOf[owner] -= 1;
        delete getApproved[tokenId];
        emit Transfer(owner, address(0), tokenId);
    }

    function approve(address to, uint256 tokenId) external {
        address owner = owners[tokenId];
        if (msg.sender != owner && !isApprovedForAll[owner][msg.sender]) {
            revert NotAuthorized(msg.sender, owner);
        }
        getApproved[tokenId] = to;
        emit Approval(owner, to, tokenId);
    }

    function setApprovalForAll(address operator, bool approved) external {
        isApprovedForAll[msg.sender][operator] = approved;
        emit ApprovalForAll(msg.sender, operator, approved);
    }

    function transferFrom(address from, address to, uint256 tokenId) public {
        address owner = owners[tokenId];
        if (owner != from) revert NotOwner(from, owner);
        if (msg.sender != owner && getApproved[tokenId] != msg.sender && !isApprovedForAll[owner][msg.sender]) {
            revert NotAuthorized(msg.sender, owner);
        }
        owners[tokenId] = to;
        balanceOf[from] -= 1;
        balanceOf[to] += 1;
        delete getApproved[tokenId];
        emit Transfer(from, to, tokenId);
    }

    function safeTransferFrom(address from, address to, uint256 tokenId) external {
        transferFrom(from, to, tokenId);
    }

    function safeTransferFrom(address from, address to, uint256 tokenId, bytes calldata) external {
        transferFrom(from, to, tokenId);
    }

    function _toString(uint256 value) internal pure returns (string memory) {
        if (value == 0) return "0";
        uint256 temp = value;
        uint256 digits;
        while (temp != 0) {
            digits++;
            temp /= 10;
        }
        bytes memory buffer = new bytes(digits);
        while (value != 0) {
            digits -= 1;
            buffer[digits] = bytes1(uint8(48 + (value % 10)));
            value /= 10;
        }
        return string(buffer);
    }
}
