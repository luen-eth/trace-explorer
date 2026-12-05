-- 0003: the storage layout for 100k+ blocks (roadmap #10).
--
-- Three changes, one rebuild:
--
-- 1. blocks, transactions and logs become RANGE-partitioned by block number
--    (2M-block-wide buckets up to 32M plus a DEFAULT partition that catches
--    anything beyond; docs/architecture.md records how to extend it). Number
--    joins every primary/unique key, as partitioning requires.
--
-- 2. blocks.raw keeps the node's payload but its transaction bodies are
--    replaced by their hashes: the transactions table is the full copy, and
--    holding both made raw the bulk of a block's storage. Withdrawals and
--    every other field stay verbatim.
--
-- 3. logs.raw is dropped. Every field it held is already a typed column
--    (address, topic0..topic3, data, the indices, removed); the typed columns
--    are now the single source of truth. topic_count is kept, so a log with
--    more than four topics is still recognisable — four is the Solidity cap
--    (topic0 plus three indexed parameters), and nothing indexed here exceeds
--    it.
--
-- lz4 TOAST compression is a database-level setting; it is applied by
-- explorer-core's migrate step, not by this file (ALTER DATABASE cannot run
-- inside a migration transaction). The copy below therefore writes rows that
-- the running session compresses with lz4.

-- ---------------------------------------------------------------- blocks
CREATE TABLE blocks_partitioned (
    instance_id       bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    number            bigint NOT NULL,
    hash              bytea  NOT NULL CHECK (octet_length(hash) = 32),
    parent_hash       bytea  NOT NULL CHECK (octet_length(parent_hash) = 32),
    timestamp         bigint NOT NULL,
    miner             bytea  CHECK (miner IS NULL OR octet_length(miner) = 20),
    gas_limit         numeric(78,0),
    gas_used          numeric(78,0),
    base_fee          numeric(78,0),
    difficulty        numeric(78,0),
    total_difficulty  numeric(78,0),
    size              numeric(78,0),
    state_root        bytea,
    transactions_root bytea,
    receipts_root     bytea,
    logs_bloom        bytea,
    extra_data        bytea,
    mix_hash          bytea,
    block_nonce       bytea,
    sha3_uncles       bytea,
    blob_gas_used     numeric(78,0),
    excess_blob_gas   numeric(78,0),
    withdrawals_root  bytea,
    tx_count          integer NOT NULL DEFAULT 0,
    canonical         boolean NOT NULL DEFAULT true,
    received_at       timestamptz NOT NULL DEFAULT now(),
    raw               jsonb   NOT NULL,
    PRIMARY KEY (instance_id, number, hash)
) PARTITION BY RANGE (number);

CREATE TABLE blocks_p000000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (0) TO (2000000);
CREATE TABLE blocks_p002000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (2000000) TO (4000000);
CREATE TABLE blocks_p004000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (4000000) TO (6000000);
CREATE TABLE blocks_p006000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (6000000) TO (8000000);
CREATE TABLE blocks_p008000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (8000000) TO (10000000);
CREATE TABLE blocks_p010000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (10000000) TO (12000000);
CREATE TABLE blocks_p012000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (12000000) TO (14000000);
CREATE TABLE blocks_p014000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (14000000) TO (16000000);
CREATE TABLE blocks_p016000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (16000000) TO (18000000);
CREATE TABLE blocks_p018000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (18000000) TO (20000000);
CREATE TABLE blocks_p020000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (20000000) TO (22000000);
CREATE TABLE blocks_p022000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (22000000) TO (24000000);
CREATE TABLE blocks_p024000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (24000000) TO (26000000);
CREATE TABLE blocks_p026000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (26000000) TO (28000000);
CREATE TABLE blocks_p028000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (28000000) TO (30000000);
CREATE TABLE blocks_p030000000
    PARTITION OF blocks_partitioned
    FOR VALUES FROM (30000000) TO (32000000);
CREATE TABLE blocks_pdefault
    PARTITION OF blocks_partitioned DEFAULT;

INSERT INTO blocks_partitioned (
    instance_id, number, hash, parent_hash, timestamp, miner, gas_limit, gas_used, base_fee,
    difficulty, total_difficulty, size, state_root, transactions_root, receipts_root, logs_bloom,
    extra_data, mix_hash, block_nonce, sha3_uncles, blob_gas_used, excess_blob_gas, withdrawals_root,
    tx_count, canonical, received_at, raw
)
SELECT
    instance_id, number, hash, parent_hash, timestamp, miner, gas_limit, gas_used, base_fee,
    difficulty, total_difficulty, size, state_root, transactions_root, receipts_root, logs_bloom,
    extra_data, mix_hash, block_nonce, sha3_uncles, blob_gas_used, excess_blob_gas, withdrawals_root,
    tx_count, canonical, received_at,
    CASE
        WHEN jsonb_typeof(raw->'transactions') = 'array' THEN
            jsonb_set(raw, '{transactions}',
                COALESCE((SELECT jsonb_agg(COALESCE(elem->'hash', 'null'::jsonb) ORDER BY ord)
                          FROM jsonb_array_elements(raw->'transactions') WITH ORDINALITY AS arr(elem, ord)),
                         '[]'::jsonb))
        ELSE raw
    END
FROM blocks;

DROP TABLE blocks;
ALTER TABLE blocks_partitioned RENAME TO blocks;

CREATE UNIQUE INDEX blocks_canonical_number_key
    ON blocks (instance_id, number) WHERE canonical;
CREATE INDEX blocks_number_idx  ON blocks (instance_id, number DESC);
CREATE INDEX blocks_parent_idx  ON blocks (instance_id, parent_hash);
-- Hash lookups no longer ride the primary key; they probe this per-partition
-- index instead.
CREATE INDEX blocks_hash_idx    ON blocks (instance_id, hash);

-- ------------------------------------------------------------ transactions
CREATE TABLE transactions_partitioned (
    instance_id            bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    hash                   bytea  NOT NULL CHECK (octet_length(hash) = 32),
    block_hash             bytea  NOT NULL CHECK (octet_length(block_hash) = 32),
    block_number           bigint NOT NULL,
    tx_index               integer NOT NULL,
    from_addr              bytea  NOT NULL CHECK (octet_length(from_addr) = 20),
    to_addr                bytea  CHECK (to_addr IS NULL OR octet_length(to_addr) = 20),
    created_contract       bytea  CHECK (created_contract IS NULL OR octet_length(created_contract) = 20),
    tx_type                smallint,
    value                  numeric(78,0) NOT NULL DEFAULT 0 CHECK (value >= 0),
    nonce                  numeric(78,0) NOT NULL DEFAULT 0 CHECK (nonce >= 0),
    gas_limit              numeric(78,0),
    gas_used               numeric(78,0),
    gas_price              numeric(78,0),
    max_fee_per_gas        numeric(78,0),
    max_priority_fee_per_gas numeric(78,0),
    effective_gas_price    numeric(78,0),
    fee                    numeric(78,0),
    input                  bytea NOT NULL DEFAULT '\x',
    input_len              integer NOT NULL DEFAULT 0,
    selector               bytea,
    status                 smallint,
    access_list            jsonb,
    signature              jsonb,
    authorization_list     jsonb,
    blob_versioned_hashes  jsonb,
    blob_gas_used          numeric(78,0),
    blob_gas_price         numeric(78,0),
    canonical              boolean NOT NULL DEFAULT true,
    reverted_reason        text,
    raw                    jsonb NOT NULL,
    PRIMARY KEY (instance_id, hash, block_hash, block_number)
) PARTITION BY RANGE (block_number);

CREATE TABLE transactions_p000000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (0) TO (2000000);
CREATE TABLE transactions_p002000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (2000000) TO (4000000);
CREATE TABLE transactions_p004000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (4000000) TO (6000000);
CREATE TABLE transactions_p006000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (6000000) TO (8000000);
CREATE TABLE transactions_p008000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (8000000) TO (10000000);
CREATE TABLE transactions_p010000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (10000000) TO (12000000);
CREATE TABLE transactions_p012000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (12000000) TO (14000000);
CREATE TABLE transactions_p014000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (14000000) TO (16000000);
CREATE TABLE transactions_p016000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (16000000) TO (18000000);
CREATE TABLE transactions_p018000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (18000000) TO (20000000);
CREATE TABLE transactions_p020000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (20000000) TO (22000000);
CREATE TABLE transactions_p022000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (22000000) TO (24000000);
CREATE TABLE transactions_p024000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (24000000) TO (26000000);
CREATE TABLE transactions_p026000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (26000000) TO (28000000);
CREATE TABLE transactions_p028000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (28000000) TO (30000000);
CREATE TABLE transactions_p030000000
    PARTITION OF transactions_partitioned
    FOR VALUES FROM (30000000) TO (32000000);
CREATE TABLE transactions_pdefault
    PARTITION OF transactions_partitioned DEFAULT;

INSERT INTO transactions_partitioned (
    instance_id, hash, block_hash, block_number, tx_index, from_addr, to_addr, created_contract,
    tx_type, value, nonce, gas_limit, gas_used, gas_price, max_fee_per_gas, max_priority_fee_per_gas,
    effective_gas_price, fee, input, input_len, selector, status, access_list, signature,
    authorization_list, blob_versioned_hashes, blob_gas_used, blob_gas_price, canonical,
    reverted_reason, raw
)
SELECT
    instance_id, hash, block_hash, block_number, tx_index, from_addr, to_addr, created_contract,
    tx_type, value, nonce, gas_limit, gas_used, gas_price, max_fee_per_gas, max_priority_fee_per_gas,
    effective_gas_price, fee, input, input_len, selector, status, access_list, signature,
    authorization_list, blob_versioned_hashes, blob_gas_used, blob_gas_price, canonical,
    reverted_reason, raw
FROM transactions;

DROP TABLE transactions;
ALTER TABLE transactions_partitioned RENAME TO transactions;

CREATE INDEX transactions_block_idx ON transactions (instance_id, block_number DESC, tx_index)
    WHERE canonical;
CREATE INDEX transactions_from_idx  ON transactions (instance_id, from_addr, block_number DESC)
    WHERE canonical;
CREATE INDEX transactions_to_idx    ON transactions (instance_id, to_addr, block_number DESC)
    WHERE canonical;
CREATE INDEX transactions_created_idx ON transactions (instance_id, created_contract)
    WHERE canonical AND created_contract IS NOT NULL;

-- ------------------------------------------------------------------- logs
-- raw is not carried over: the typed columns below hold every field it had.
CREATE TABLE logs_partitioned (
    id           bigint GENERATED ALWAYS AS IDENTITY,
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    block_number bigint NOT NULL,
    block_hash   bytea  NOT NULL,
    tx_hash      bytea  NOT NULL,
    tx_index     integer NOT NULL,
    log_index    integer NOT NULL,
    address      bytea  NOT NULL CHECK (octet_length(address) = 20),
    topic0       bytea,
    topic1       bytea,
    topic2       bytea,
    topic3       bytea,
    topic_count  smallint NOT NULL DEFAULT 0,
    data         bytea  NOT NULL DEFAULT '\x',
    removed      boolean NOT NULL DEFAULT false,
    canonical    boolean NOT NULL DEFAULT true,
    PRIMARY KEY (id, block_number),
    UNIQUE (instance_id, block_number, block_hash, tx_hash, log_index)
) PARTITION BY RANGE (block_number);

CREATE TABLE logs_p000000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (0) TO (2000000);
CREATE TABLE logs_p002000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (2000000) TO (4000000);
CREATE TABLE logs_p004000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (4000000) TO (6000000);
CREATE TABLE logs_p006000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (6000000) TO (8000000);
CREATE TABLE logs_p008000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (8000000) TO (10000000);
CREATE TABLE logs_p010000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (10000000) TO (12000000);
CREATE TABLE logs_p012000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (12000000) TO (14000000);
CREATE TABLE logs_p014000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (14000000) TO (16000000);
CREATE TABLE logs_p016000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (16000000) TO (18000000);
CREATE TABLE logs_p018000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (18000000) TO (20000000);
CREATE TABLE logs_p020000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (20000000) TO (22000000);
CREATE TABLE logs_p022000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (22000000) TO (24000000);
CREATE TABLE logs_p024000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (24000000) TO (26000000);
CREATE TABLE logs_p026000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (26000000) TO (28000000);
CREATE TABLE logs_p028000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (28000000) TO (30000000);
CREATE TABLE logs_p030000000
    PARTITION OF logs_partitioned
    FOR VALUES FROM (30000000) TO (32000000);
CREATE TABLE logs_pdefault
    PARTITION OF logs_partitioned DEFAULT;

INSERT INTO logs_partitioned (
    id, instance_id, block_number, block_hash, tx_hash, tx_index, log_index, address,
    topic0, topic1, topic2, topic3, topic_count, data, removed, canonical
) OVERRIDING SYSTEM VALUE
SELECT
    id, instance_id, block_number, block_hash, tx_hash, tx_index, log_index, address,
    topic0, topic1, topic2, topic3, topic_count, data, removed, canonical
FROM logs;

DROP TABLE logs;
ALTER TABLE logs_partitioned RENAME TO logs;

-- The identity sequence continues above the highest copied id; on an empty
-- table it restarts at 1 (the is_called flag follows the row count).
SELECT setval(pg_get_serial_sequence('logs', 'id'),
              (SELECT COALESCE(MAX(id), 0) + 1 FROM logs) - 1,
              (SELECT COALESCE(MAX(id), 0) > 0 FROM logs));

CREATE INDEX logs_block_idx   ON logs (instance_id, block_number DESC) WHERE canonical;
CREATE INDEX logs_address_idx ON logs (instance_id, address, block_number DESC) WHERE canonical;
CREATE INDEX logs_topic0_idx  ON logs (instance_id, topic0, block_number DESC) WHERE canonical;
