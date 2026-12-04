# Fixture artifacts

The `Fixture*.abi/.bin/.bin-runtime` files are produced from
`fixtures/contracts/*.sol` by the pinned compiler image
`ethereum/solc:0.8.28` with `--evm-version shanghai --optimize --metadata-hash none`
(see `make artifacts`). They are committed so that the fixture image does not
need the compiler at runtime.

`EntryPoint.*` is the official ERC-4337 EntryPoint v0.7.0 artifact from
`@account-abstraction/contracts@0.7.0` (published on npm, fetched from
jsDelivr; package license GPL-3.0), used only by the isolated test network.
The fixture tool verifies the deployed bytecode hash against
`EntryPoint.bin-runtime` before recording an EntryPoint version, so a contract
with a similar event signature is never treated as a real EntryPoint.

`FixtureErc20.bin-runtime` etc. are the deployed bytecode used for the same
verification of fixture contracts.
