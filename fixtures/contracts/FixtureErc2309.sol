// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// ERC-721 that can announce a range of mints with ERC-2309
/// ConsecutiveTransfer, which must be stored as a range, not expanded.
contract FixtureErc2309 {
    string public name = "Range Collection";
    string public symbol = "RANGE";

    mapping(uint256 => address) public ownerOf;
    mapping(address => uint256) public balanceOf;

    event Transfer(address indexed from, address indexed to, uint256 indexed tokenId);
    event ConsecutiveTransfer(
        uint256 indexed fromTokenId, uint256 toTokenId, address indexed fromAddress,
        address indexed toAddress
    );

    function supportsInterface(bytes4 id) external pure returns (bool) {
        return id == 0x01ffc9a7 || id == 0x80ac58cd || id == 0x5b5e139f;
    }

    function tokenURI(uint256 tokenId) external view returns (string memory) {
        require(ownerOf[tokenId] != address(0), "nonexistent");
        return "data:application/json;base64,eyJuYW1lIjogIlJhbmdlICNpbnNpZGUiLCAiZGVzY3JpcHRpb24iOiAiRVJDLTIzMDkgcmFuZ2UgbWV0YWRhdGEsIHVudHJ1c3RlZC4iLCAiYXR0cmlidXRlcyI6IFtdfQ==";
    }

    function mintConsecutive(address to, uint256 fromId, uint256 count) external {
        ownerOf[fromId] = to;
        balanceOf[to] += count;
        emit ConsecutiveTransfer(fromId, fromId + count - 1, address(0), to);
    }

    function mintSingle(address to, uint256 tokenId) external {
        require(ownerOf[tokenId] == address(0), "exists");
        ownerOf[tokenId] = to;
        balanceOf[to] += 1;
        emit Transfer(address(0), to, tokenId);
    }

    function transferFrom(address from, address to, uint256 tokenId) external {
        require(ownerOf[tokenId] == from, "not owner");
        require(msg.sender == from, "not authorized");
        ownerOf[tokenId] = to;
        balanceOf[from] -= 1;
        balanceOf[to] += 1;
        emit Transfer(from, to, tokenId);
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
