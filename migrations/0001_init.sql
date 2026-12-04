-- EVM Explorer initial schema.
-- Conventions:
--   * hashes/addresses are stored as bytea with exact length checks
--   * EVM uint256 values are NUMERIC(78,0) with a 0..2^256-1 range check
--   * timestamps that belong to the chain are unix seconds (bigint)
--   * raw JSON payloads are kept verbatim in jsonb "raw" columns

CREATE TABLE chain_instances (
    id              bigserial PRIMARY KEY,
    chain_id        bigint      NOT NULL,
    network_id      text,
    genesis_hash    bytea       NOT NULL CHECK (octet_length(genesis_hash) = 32),
    rpc_url         text        NOT NULL,
    label           text        NOT NULL,
    client_version  text,
    evm_hardfork    text,
    head_number     bigint,
    head_hash       bytea,
    head_timestamp  bigint,
    start_block     bigint      NOT NULL DEFAULT 0,
    end_block       bigint,
    archive_checked_at timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    reset_count     integer     NOT NULL DEFAULT 0,
    epoch           integer     NOT NULL DEFAULT 0,
    active          boolean     NOT NULL DEFAULT true,
    UNIQUE (chain_id, genesis_hash, rpc_url, epoch)
);

-- One row per observed block, including blocks that were later orphaned.
CREATE TABLE blocks (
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
    PRIMARY KEY (instance_id, hash)
);
CREATE UNIQUE INDEX blocks_canonical_number_key
    ON blocks (instance_id, number) WHERE canonical;
CREATE INDEX blocks_number_idx  ON blocks (instance_id, number DESC);
CREATE INDEX blocks_parent_idx  ON blocks (instance_id, parent_hash);

-- Transaction "occurrences": the same transaction hash may legitimately appear in
-- more than one block across a reorg, so block_hash is part of the identity.
CREATE TABLE transactions (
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
    PRIMARY KEY (instance_id, hash, block_hash)
);
CREATE INDEX transactions_block_idx ON transactions (instance_id, block_number DESC, tx_index)
    WHERE canonical;
CREATE INDEX transactions_from_idx  ON transactions (instance_id, from_addr, block_number DESC)
    WHERE canonical;
CREATE INDEX transactions_to_idx    ON transactions (instance_id, to_addr, block_number DESC)
    WHERE canonical;
CREATE INDEX transactions_created_idx ON transactions (instance_id, created_contract)
    WHERE canonical AND created_contract IS NOT NULL;

CREATE TABLE receipts (
    instance_id         bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    tx_hash             bytea  NOT NULL CHECK (octet_length(tx_hash) = 32),
    block_hash          bytea  NOT NULL CHECK (octet_length(block_hash) = 32),
    tx_index            integer NOT NULL,
    status              smallint,
    cumulative_gas_used numeric(78,0),
    gas_used            numeric(78,0),
    effective_gas_price numeric(78,0),
    contract_address    bytea,
    logs_bloom          bytea,
    blob_gas_used       numeric(78,0),
    blob_gas_price     numeric(78,0),
    revert_data         bytea,
    canonical           boolean NOT NULL DEFAULT true,
    raw                 jsonb NOT NULL,
    PRIMARY KEY (instance_id, tx_hash, block_hash)
);

CREATE TABLE logs (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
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
    raw          jsonb   NOT NULL,
    UNIQUE (instance_id, block_hash, tx_hash, log_index)
);
CREATE INDEX logs_block_idx   ON logs (instance_id, block_number DESC) WHERE canonical;
CREATE INDEX logs_address_idx ON logs (instance_id, address, block_number DESC) WHERE canonical;
CREATE INDEX logs_topic0_idx  ON logs (instance_id, topic0, block_number DESC) WHERE canonical;

-- Execution traces. Each node is addressed by a deterministic path such as
-- "root", "root/0", "root/0/1" so that internal call ordering is stable.
CREATE TABLE traces (
    id             bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id    bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    tx_hash        bytea  NOT NULL,
    block_hash     bytea  NOT NULL,
    block_number   bigint NOT NULL,
    path           text   NOT NULL,
    parent_path    text,
    depth          integer NOT NULL,
    order_index    integer NOT NULL,
    call_type      text   NOT NULL,
    from_addr      bytea,
    to_addr        bytea,
    code_address   bytea,
    value          numeric(78,0) NOT NULL DEFAULT 0,
    input          bytea,
    output         bytea,
    gas            numeric(78,0),
    gas_used       numeric(78,0),
    error          text,
    reverted       boolean NOT NULL DEFAULT false,
    frame_success  boolean NOT NULL DEFAULT true,
    committed_effect boolean NOT NULL DEFAULT true,
    created_address bytea,
    precompile     boolean NOT NULL DEFAULT false,
    top_level      boolean NOT NULL DEFAULT false,
    canonical      boolean NOT NULL DEFAULT true,
    decode_error   text,
    raw            jsonb,
    UNIQUE (instance_id, tx_hash, block_hash, path)
);
CREATE INDEX traces_tx_idx      ON traces (instance_id, tx_hash) WHERE canonical;
CREATE INDEX traces_from_idx    ON traces (instance_id, from_addr);
CREATE INDEX traces_to_idx      ON traces (instance_id, to_addr);
CREATE INDEX traces_created_idx ON traces (instance_id, created_address) WHERE created_address IS NOT NULL;

CREATE TABLE addresses (
    instance_id     bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address         bytea  NOT NULL CHECK (octet_length(address) = 20),
    is_contract     boolean NOT NULL DEFAULT false,
    first_seen_block bigint,
    last_seen_block bigint,
    code_hash       bytea,
    code_len        integer,
    balance_checked_block bigint,
    created_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, address)
);

CREATE TABLE contracts (
    instance_id      bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address          bytea  NOT NULL CHECK (octet_length(address) = 20),
    creator          bytea,
    creation_tx_hash bytea,
    creation_block   bigint,
    bytecode         bytea,
    code_hash        bytea,
    verification     text NOT NULL DEFAULT 'unverified',
    match_type       text,
    abi              jsonb,
    source_name      text,
    source_code      text,
    compiler_version text,
    compiler_settings jsonb,
    library_links    jsonb,
    immutable_refs   jsonb,
    proxy_kind       text,
    implementation   bytea,
    beacon           bytea,
    clone_of         bytea,
    is_deployment    boolean NOT NULL DEFAULT true,
    entry_point_version text,
    verified_at      timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, address)
);
CREATE INDEX contracts_proxy_idx ON contracts (instance_id, implementation)
    WHERE implementation IS NOT NULL;

-- Failed or reverted creation attempts are kept; they never created an account.
CREATE TABLE creation_attempts (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    tx_hash      bytea NOT NULL,
    block_hash   bytea NOT NULL,
    block_number bigint NOT NULL,
    trace_path   text NOT NULL DEFAULT 'root',
    depth        integer NOT NULL DEFAULT 0,
    creator      bytea,
    factory      bytea,
    init_code    bytea,
    init_code_len integer,
    predicted_address bytea,
    succeeded    boolean NOT NULL DEFAULT false,
    runtime_code_hash bytea,
    error        text,
    canonical    boolean NOT NULL DEFAULT true,
    raw          jsonb,
    UNIQUE (instance_id, tx_hash, block_hash, trace_path)
);
CREATE INDEX creation_attempts_block_idx ON creation_attempts (instance_id, block_number DESC);

CREATE TABLE token_contracts (
    instance_id   bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address       bytea  NOT NULL CHECK (octet_length(address) = 20),
    standard      text   NOT NULL,
    name          text,
    symbol        text,
    decimals      integer,
    total_supply  numeric(78,0),
    metadata_state text NOT NULL DEFAULT 'unknown',
    detection     jsonb  NOT NULL DEFAULT '{}'::jsonb,
    detection_block bigint,
    decimals_source text,
    confidence    text NOT NULL DEFAULT 'unknown',
    first_seen_block bigint,
    last_seen_block  bigint,
    PRIMARY KEY (instance_id, address, standard)
);
CREATE INDEX token_contracts_symbol_idx ON token_contracts (instance_id, lower(symbol));

CREATE TABLE token_transfers (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    token        bytea  NOT NULL,
    standard     text   NOT NULL,
    from_addr    bytea,
    to_addr      bytea,
    amount       numeric(78,0) NOT NULL DEFAULT 0,
    token_id     numeric(78,0),
    operator     bytea,
    batch_index  integer NOT NULL DEFAULT 0,
    kind         text NOT NULL DEFAULT 'transfer',
    tx_hash      bytea  NOT NULL,
    block_hash   bytea  NOT NULL,
    block_number bigint NOT NULL,
    log_index    integer NOT NULL,
    canonical    boolean NOT NULL DEFAULT true,
    UNIQUE (instance_id, block_hash, tx_hash, log_index, batch_index)
);
CREATE INDEX token_transfers_token_idx ON token_transfers (instance_id, token, block_number DESC) WHERE canonical;
CREATE INDEX token_transfers_from_idx  ON token_transfers (instance_id, from_addr, block_number DESC) WHERE canonical;
CREATE INDEX token_transfers_to_idx    ON token_transfers (instance_id, to_addr, block_number DESC) WHERE canonical;
CREATE INDEX token_transfers_tokenid_idx ON token_transfers (instance_id, token, token_id);
CREATE INDEX token_transfers_account_idx ON token_transfers (instance_id, block_number DESC) WHERE canonical;

CREATE TABLE token_approvals (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    token        bytea  NOT NULL,
    standard     text   NOT NULL,
    kind         text   NOT NULL,   -- approval | approvalForAll | permit
    owner        bytea,
    spender      bytea,
    operator     bytea,
    amount       numeric(78,0),
    approved     boolean,
    token_id     numeric(78,0),
    deadline     numeric(78,0),
    tx_hash      bytea NOT NULL,
    block_hash   bytea NOT NULL,
    block_number bigint NOT NULL,
    log_index    integer NOT NULL,
    canonical    boolean NOT NULL DEFAULT true
);
CREATE INDEX token_approvals_owner_idx ON token_approvals (instance_id, owner, block_number DESC) WHERE canonical;
CREATE INDEX token_approvals_token_idx ON token_approvals (instance_id, token, block_number DESC) WHERE canonical;

-- Attribute to on-chain state reads (latest block at read time).
CREATE TABLE balance_snapshots (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address      bytea  NOT NULL,
    token        bytea,               -- NULL = native balance
    kind         text   NOT NULL,     -- native | erc20 | erc721_count | erc1155
    token_id     numeric(78,0),
    balance      numeric(78,0) NOT NULL,
    block_number bigint NOT NULL,
    block_hash   bytea  NOT NULL,
    source       text   NOT NULL DEFAULT 'balanceOf',
    checked_at   timestamptz NOT NULL DEFAULT now(),
    -- A native balance has no token, so NULL must compare equal for the upsert.
    UNIQUE NULLS NOT DISTINCT (instance_id, address, kind, token, token_id)
);

CREATE TABLE nft_ownership (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    token        bytea  NOT NULL,
    token_id     numeric(78,0) NOT NULL,
    standard     text   NOT NULL,
    owner        bytea  NOT NULL,
    amount       numeric(78,0) NOT NULL DEFAULT 1,
    range_start  numeric(78,0) NOT NULL DEFAULT 0,
    range_end    numeric(78,0) NOT NULL DEFAULT 0,
    block_number bigint NOT NULL,
    tx_index     integer NOT NULL DEFAULT 0,
    log_index    integer NOT NULL DEFAULT 0,
    batch_index  integer NOT NULL DEFAULT 0,
    tx_hash      bytea,
    block_hash   bytea,
    canonical    boolean NOT NULL DEFAULT true,
    UNIQUE (instance_id, block_hash, tx_hash, log_index, batch_index, token_id)
);
CREATE INDEX nft_ownership_owner_idx ON nft_ownership (instance_id, owner) WHERE canonical;
CREATE INDEX nft_ownership_token_idx ON nft_ownership (instance_id, token, token_id, block_number DESC) WHERE canonical;
CREATE INDEX nft_ownership_range_idx ON nft_ownership (instance_id, token, range_start, range_end) WHERE canonical;

CREATE TABLE token_metadata_requests (
    instance_id   bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address       bytea  NOT NULL,
    token_id      numeric(78,0) NOT NULL DEFAULT 0,
    standard      text NOT NULL,
    uri           text,
    state         text NOT NULL DEFAULT 'pending',
    attempts      integer NOT NULL DEFAULT 0,
    last_error    text,
    fetched_at    timestamptz,
    payload       jsonb,
    PRIMARY KEY (instance_id, address, token_id, standard)
);

-- Shape-level flags that are not proof of a standard (for example an
-- ERC-4337 EntryPoint candidate). Only verified registry entries may promote
-- a flag to a decoded feature.
CREATE TABLE contract_flags (
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address      bytea  NOT NULL,
    flag         text   NOT NULL,
    detail       jsonb   NOT NULL DEFAULT '{}'::jsonb,
    detected_block bigint,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, address, flag)
);

CREATE TABLE proxy_history (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id   bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address       bytea  NOT NULL,
    kind          text   NOT NULL,      -- eip1967 | beacon | eip1167 | uups
    first_seen_block bigint NOT NULL,
    last_seen_block  bigint,
    implementation bytea,
    beacon        bytea,
    changed_tx    bytea,
    UNIQUE (instance_id, address, kind, first_seen_block)
);

CREATE TABLE abi_artifacts (
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    address      bytea  NOT NULL,
    match_type   text   NOT NULL,
    abi          jsonb  NOT NULL,
    source_name  text,
    has_source   boolean NOT NULL DEFAULT false,
    verified_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, address, match_type)
);

CREATE TABLE user_operations (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id   bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    entry_point   bytea  NOT NULL,
    user_op_hash  bytea  NOT NULL,
    sender        bytea,
    nonce         numeric(78,0),
    paymaster     bytea,
    factory       bytea,
    success       boolean,
    actual_gas_cost numeric(78,0),
    actual_gas_used numeric(78,0),
    bundle_tx     bytea  NOT NULL,
    block_number  bigint NOT NULL,
    block_hash    bytea  NOT NULL,
    log_index     integer NOT NULL,
    canonical     boolean NOT NULL DEFAULT true,
    entry_point_version text,
    raw           jsonb,
    UNIQUE (instance_id, entry_point, user_op_hash, block_hash)
);

CREATE TABLE indexer_checkpoints (
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    name         text   NOT NULL,
    block_number bigint NOT NULL,
    block_hash   bytea  NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, name)
);

-- Durable work queue. Enrichment (trace, token decode, metadata) is asynchronous
-- and independently tracked; a landed block does not imply completeness.
CREATE TABLE index_jobs (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    instance_id   bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    kind          text   NOT NULL,
    block_number  bigint NOT NULL,
    block_hash    bytea  NOT NULL,
    tx_hash       bytea,
    payload       jsonb,
    status        text   NOT NULL DEFAULT 'pending',
    attempts      integer NOT NULL DEFAULT 0,
    max_attempts  integer NOT NULL DEFAULT 8,
    available_at  timestamptz NOT NULL DEFAULT now(),
    locked_by     text,
    locked_at     timestamptz,
    last_error    text,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (instance_id, kind, block_hash, tx_hash, payload)
);
CREATE INDEX index_jobs_ready_idx ON index_jobs (instance_id, status, available_at);
CREATE INDEX index_jobs_block_idx ON index_jobs (instance_id, block_number);

CREATE TABLE enrichment_coverage (
    instance_id   bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    kind          text   NOT NULL,     -- trace | token | metadata | balance
    as_of_block   bigint NOT NULL,
    complete_through bigint NOT NULL DEFAULT 0,
    pending       bigint NOT NULL DEFAULT 0,
    failed        bigint NOT NULL DEFAULT 0,
    supported     text   NOT NULL DEFAULT 'unknown',
    detail        text,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, kind)
);

CREATE TABLE rpc_capabilities (
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    method       text   NOT NULL,
    variant      text   NOT NULL DEFAULT '',
    status       text   NOT NULL,      -- supported | unsupported | unknown | error
    detail       text,
    probed_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, method, variant)
);

CREATE TABLE aggregate_stats (
    instance_id    bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    bucket         text   NOT NULL,    -- network
    total_blocks   bigint NOT NULL DEFAULT 0,
    total_transactions bigint NOT NULL DEFAULT 0,
    total_transfers bigint NOT NULL DEFAULT 0,
    total_contracts bigint NOT NULL DEFAULT 0,
    total_addresses bigint NOT NULL DEFAULT 0,
    total_tokens   bigint NOT NULL DEFAULT 0,
    extra          jsonb  NOT NULL DEFAULT '{}'::jsonb,
    is_estimate    boolean NOT NULL DEFAULT false,
    updated_at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (instance_id, bucket)
);

CREATE TABLE daily_stats (
    instance_id  bigint NOT NULL REFERENCES chain_instances(id) ON DELETE CASCADE,
    day          date   NOT NULL,
    blocks       bigint NOT NULL DEFAULT 0,
    transactions bigint NOT NULL DEFAULT 0,
    transfers    bigint NOT NULL DEFAULT 0,
    gas_used     numeric(78,0) NOT NULL DEFAULT 0,
    fees         numeric(78,0) NOT NULL DEFAULT 0,
    PRIMARY KEY (instance_id, day)
);
