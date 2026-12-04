-- Curated address labels. A label is metadata, not chain data: every row names
-- its source, and nothing is guessed.

CREATE TABLE address_labels (
    address bytea PRIMARY KEY CHECK (octet_length(address) = 20),
    label   text  NOT NULL,
    kind    text  NOT NULL,
    source  text  NOT NULL
);

-- Two labels with a source. The Titan Builder address is the fee recipient
-- labeled by Etherscan; the Uniswap v4 PoolManager is the address published in
-- the Uniswap v4 deployment addresses.
INSERT INTO address_labels (address, label, kind, source) VALUES
    ('\x4838b106fce9647bdf1e7877bf73ce8b0bad5f97', 'Titan Builder', 'builder',
     'Etherscan address label (https://etherscan.io/address/0x4838b106fce9647bdf1e7877bf73ce8b0bad5f97)'),
    ('\x000000000004444c5dc75cb358380d2e3de08a90', 'Uniswap V4: Pool Manager', 'contract',
     'Uniswap v4 deployment addresses (https://docs.uniswap.org/contracts/v4/deployments)');
