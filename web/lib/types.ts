// Types for the explorer HTTP/JSON contract (v1). See docs/api.md.
//
// Fields are optional and/or nullable on purpose: the response is untrusted
// network data, so every render path must tolerate a missing field instead of
// printing "undefined". Integers that can exceed 2^53 are decimal strings and
// are never converted with Number().

export type Nullable<T> = T | null;

/** Status of an optional node capability, as probed by the indexer. */
export type CapabilityStatus = "supported" | "unsupported" | "unknown";

export type VerificationStatus = "full" | "partial" | "unverified";

export type MetadataState = "ok" | "partial" | "unknown" | "pending" | "error";

export type TokenStandard = "erc20" | "erc721" | "erc1155" | "unknown" | string;

export type TraceCallType =
  | "CALL"
  | "STATICCALL"
  | "DELEGATECALL"
  | "CALLCODE"
  | "CREATE"
  | "CREATE2"
  | "SELFDESTRUCT"
  | string;

/* ------------------------------------------------------------------ errors */

export type ApiErrorKind =
  | "not_found"
  | "bad_request"
  | "not_ready"
  | "unavailable"
  | "invalid_response";

export interface ApiError {
  kind: ApiErrorKind;
  status: number | null;
  code: string | null;
  message: string;
}

/** Every server-side fetch resolves to this union and never throws. */
export type ApiResult<T> = { ok: true; data: T } | { ok: false; error: ApiError };

export interface ApiErrorBody {
  error?: {
    code?: Nullable<string>;
    message?: Nullable<string>;
  };
}

/* ------------------------------------------------------------------ status */

export interface ChainInfo {
  label?: Nullable<string>;
  chain_id?: Nullable<number>;
  network_id?: Nullable<string>;
  genesis_hash?: Nullable<string>;
  client_version?: Nullable<string>;
  instance_id?: Nullable<number>;
  reset_count?: Nullable<number>;
}

export interface HeadInfo {
  number?: Nullable<number>;
  hash?: Nullable<string>;
  timestamp?: Nullable<number>;
  iso?: Nullable<string>;
}

export interface IndexedInfo {
  number?: Nullable<number>;
  hash?: Nullable<string>;
  synced?: Nullable<boolean>;
  lag?: Nullable<number>;
}

export interface SyncInfo {
  mode?: Nullable<string>;
  backfill_from?: Nullable<number>;
  backfill_to?: Nullable<number>;
  progress_pct?: Nullable<number>;
}

export interface CoverageEntry {
  kind?: Nullable<string>;
  as_of_block?: Nullable<number>;
  complete_through?: Nullable<number>;
  pending?: Nullable<number>;
  failed?: Nullable<number>;
  supported?: Nullable<CapabilityStatus>;
  detail?: Nullable<string>;
}

export interface CapabilityItem {
  method?: Nullable<string>;
  variant?: Nullable<string>;
  status?: Nullable<CapabilityStatus>;
  detail?: Nullable<string>;
  probed_at?: Nullable<string>;
}

export interface Capabilities {
  probed?: Nullable<boolean>;
  note?: Nullable<string>;
  supported?: Nullable<number>;
  unsupported?: Nullable<number>;
  unknown?: Nullable<number>;
  items?: CapabilityItem[];
}

export interface Stats {
  blocks?: Nullable<number>;
  transactions?: Nullable<number>;
  transfers?: Nullable<number>;
  contracts?: Nullable<number>;
  addresses?: Nullable<number>;
  tokens?: Nullable<number>;
  is_estimate?: Nullable<boolean>;
}

export interface Queues {
  jobs_pending?: Nullable<number>;
  jobs_failed?: Nullable<number>;
  jobs_running?: Nullable<number>;
  rpc_ok?: Nullable<boolean>;
  last_error?: Nullable<string>;
}

export interface Confirmation {
  confirmations?: Nullable<number>;
  safe?: Nullable<number>;
  finalized?: Nullable<number>;
}

export interface StatusResponse {
  chain?: ChainInfo;
  head?: HeadInfo;
  indexed?: IndexedInfo;
  canonical?: HeadInfo;
  sync?: SyncInfo;
  coverage?: CoverageEntry[];
  capabilities?: Capabilities;
  stats?: Stats;
  queues?: Queues;
  confirmation?: Confirmation;
}

/* -------------------------------------------------------------- pagination */

export interface ListEnvelope<T> {
  items?: T[];
  next_cursor?: Nullable<string>;
  has_more?: Nullable<boolean>;
}

/* ------------------------------------------------------------------ blocks */

export interface BlockSummary {
  number?: Nullable<number>;
  hash?: Nullable<string>;
  parent_hash?: Nullable<string>;
  timestamp?: Nullable<number>;
  iso?: Nullable<string>;
  tx_count?: Nullable<number>;
  gas_used?: Nullable<string>;
  gas_limit?: Nullable<string>;
  base_fee?: Nullable<string>;
  miner?: Nullable<string>;
  canonical?: Nullable<boolean>;
  size?: Nullable<string>;
}

export interface BlockDetail extends BlockSummary {
  burnt_fees?: Nullable<string>;
  tips?: Nullable<string>;
  total_fees?: Nullable<string>;
  withdrawal_count?: Nullable<number>;
  withdrawal_total?: Nullable<string>;
  internal_tx_count?: Nullable<number>;
  actions?: {
    eth_transfer?: Nullable<number>;
    token_transfer?: Nullable<number>;
    token_approval?: Nullable<number>;
    contract_creation?: Nullable<number>;
    failed?: Nullable<number>;
  };
  finality?: Nullable<{ status?: Nullable<string>; reason?: Nullable<string> }>;
  miner_label?: Nullable<string>;
  gas_used_pct?: Nullable<string>;
  gas_target_pct?: Nullable<string>;
  difficulty?: Nullable<string>;
  total_difficulty?: Nullable<string>;
  state_root?: Nullable<string>;
  transactions_root?: Nullable<string>;
  receipts_root?: Nullable<string>;
  logs_bloom?: Nullable<string>;
  extra_data?: Nullable<string>;
  mix_hash?: Nullable<string>;
  nonce?: Nullable<string>;
  sha3_uncles?: Nullable<string>;
  blob_gas_used?: Nullable<string>;
  excess_blob_gas?: Nullable<string>;
  withdrawals_root?: Nullable<string>;
  raw?: unknown;
}

export interface BlockNeighbor {
  number?: Nullable<number>;
  hash?: Nullable<string>;
}

export interface BlockDetailResponse {
  block?: BlockDetail;
  transactions?: TransactionSummary[];
  neighbors?: {
    prev?: Nullable<BlockNeighbor>;
    next?: Nullable<BlockNeighbor>;
  };
}

/* ------------------------------------------------------------ transactions */

export interface TransactionSummary {
  hash?: Nullable<string>;
  method?: Nullable<string>;
  action?: Nullable<string>;
  direction?: Nullable<string>;
  token_transfer_count?: Nullable<number>;
  from?: Nullable<string>;
  to?: Nullable<string>;
  created_contract?: Nullable<string>;
  value?: Nullable<string>;
  type?: Nullable<number>;
  status?: Nullable<number>;
  fee?: Nullable<string>;
  tx_index?: Nullable<number>;
  block_number?: Nullable<number>;
  timestamp?: Nullable<number>;
  iso?: Nullable<string>;
}

export interface FeeBreakdown {
  gas_used?: Nullable<string>;
  effective_gas_price?: Nullable<string>;
  l1_data_fee?: Nullable<string>;
  blob_fee?: Nullable<string>;
}

export interface SignatureParts {
  v?: Nullable<string>;
  r?: Nullable<string>;
  s?: Nullable<string>;
}

export interface TransactionDetail {
  from_label?: Nullable<string>;
  to_label?: Nullable<string>;
  method?: Nullable<{ name?: Nullable<string>; signature?: Nullable<string>; note?: Nullable<string> }>;
  hash?: Nullable<string>;
  block_number?: Nullable<number>;
  block_hash?: Nullable<string>;
  tx_index?: Nullable<number>;
  from?: Nullable<string>;
  to?: Nullable<string>;
  created_contract?: Nullable<string>;
  value?: Nullable<string>;
  value_hex?: Nullable<string>;
  nonce?: Nullable<string>;
  type?: Nullable<number>;
  gas_limit?: Nullable<string>;
  gas_used?: Nullable<string>;
  gas_price?: Nullable<string>;
  max_fee_per_gas?: Nullable<string>;
  max_priority_fee_per_gas?: Nullable<string>;
  effective_gas_price?: Nullable<string>;
  fee?: Nullable<string>;
  fee_breakdown?: Nullable<FeeBreakdown>;
  input?: Nullable<string>;
  input_len?: Nullable<number>;
  selector?: Nullable<string>;
  decoded?: Nullable<DecodedCall>;
  status?: Nullable<number>;
  confirmations?: Nullable<number>;
  canonical?: Nullable<boolean>;
  access_list?: unknown;
  signature?: Nullable<SignatureParts>;
  authorization_list?: unknown;
  blob_versioned_hashes?: Nullable<string[]>;
  raw?: unknown;
}

/** Shape returned by the backend when it decodes a calldata selector. */
export interface DecodedCall {
  name?: Nullable<string>;
  signature?: Nullable<string>;
  arguments?: Nullable<unknown>;
  parameters?: Nullable<unknown>;
}

export interface ReceiptInfo {
  status?: Nullable<number>;
  gas_used?: Nullable<string>;
  effective_gas_price?: Nullable<string>;
  contract_address?: Nullable<string>;
  logs_count?: Nullable<number>;
  raw?: unknown;
}

export interface Occurrence {
  block_number?: Nullable<number>;
  block_hash?: Nullable<string>;
  canonical?: Nullable<boolean>;
}

export interface UserOpEventInfo {
  entry_point?: Nullable<string>;
  user_op_hash?: Nullable<string>;
  sender?: Nullable<string>;
  paymaster?: Nullable<string>;
  nonce?: Nullable<string>;
  success?: Nullable<boolean>;
  actual_gas_cost?: Nullable<string>;
  actual_gas_used?: Nullable<string>;
}

export interface LogEntry {
  log_index?: Nullable<number>;
  address?: Nullable<string>;
  topics?: string[];
  data?: Nullable<string>;
  summary?: Nullable<string>;
  standard?: Nullable<string>;
  user_ops?: Nullable<UserOpEventInfo[]>;
  block_number?: Nullable<number>;
  block_hash?: Nullable<string>;
  tx_hash?: Nullable<string>;
  block_timestamp?: Nullable<number>;
  canonical?: Nullable<boolean>;
}

export interface TraceFrame {
  path?: Nullable<string>;
  parent_path?: Nullable<string>;
  depth?: Nullable<number>;
  call_type?: Nullable<TraceCallType>;
  from?: Nullable<string>;
  to?: Nullable<string>;
  value?: Nullable<string>;
  input?: Nullable<string>;
  output?: Nullable<string>;
  gas?: Nullable<string>;
  gas_used?: Nullable<string>;
  error?: Nullable<string>;
  frame_success?: Nullable<boolean>;
  committed_effect?: Nullable<boolean>;
  created_address?: Nullable<string>;
  precompile?: Nullable<boolean>;
  top_level?: Nullable<boolean>;
}

export interface TraceInfo {
  state?: Nullable<"pending" | "failed" | "unsupported" | "unknown" | "collected">;
  complete?: Nullable<boolean>;
  note?: Nullable<string>;
  supported?: Nullable<boolean>;
  frames?: TraceFrame[];
}

export interface TokenTransfer {
  standard?: Nullable<TokenStandard>;
  kind?: Nullable<string>;
  token?: Nullable<string>;
  from?: Nullable<string>;
  to?: Nullable<string>;
  amount?: Nullable<string>;
  token_id?: Nullable<string>;
  batch_index?: Nullable<number>;
  /** Token metadata joined by the API; null when the token is not detected. */
  symbol?: Nullable<string>;
  name?: Nullable<string>;
  decimals?: Nullable<number>;
  tx_hash?: Nullable<string>;
  block_number?: Nullable<number>;
}

export interface TransactionDetailResponse {
  transaction?: TransactionDetail;
  receipt?: ReceiptInfo;
  occurrences?: Occurrence[];
  logs?: LogEntry[];
  trace?: TraceInfo;
  token_transfers?: TokenTransfer[];
}

/** One account touched by the transaction, per the node's prestate tracer. */
export interface StateDiffAccount {
  address: string;
  balance?: { before?: string | null; after?: string | null; state?: string };
  nonce?: { before?: string | null; after?: string | null; state?: string };
  code?: { before?: string | null; after?: string | null; state?: string };
  storage?: Array<{ key: string; before?: string | null; after?: string | null; state?: string }>;
}

/**
 * The state-diff answer. `supported: false` carries the node's own reason;
 * the UI must never render a diff the node did not return.
 */
export interface StateDiffResponse {
  supported: boolean;
  reason?: string;
  tracer?: string;
  diffMode?: boolean;
  block_number?: number;
  accounts?: StateDiffAccount[];
}

/* --------------------------------------------------------------- addresses */

export interface AddressInfo {
  address?: Nullable<string>;
  label?: Nullable<string>;
  is_contract?: Nullable<boolean>;
  first_seen_block?: Nullable<number>;
  last_seen_block?: Nullable<number>;
  code_hash?: Nullable<string>;
  code_len?: Nullable<number>;
}

export interface NativeBalance {
  balance?: Nullable<string>;
  block_number?: Nullable<number>;
  block_hash?: Nullable<string>;
  source?: Nullable<string>;
}

export interface AddressCounters {
  transactions?: Nullable<number>;
  internal?: Nullable<number>;
  token_transfers?: Nullable<number>;
  logs?: Nullable<number>;
  creations?: Nullable<number>;
  is_estimate?: Nullable<boolean>;
}

export interface AddressTokenHolding {
  token?: Nullable<string>;
  standard?: Nullable<TokenStandard>;
  balance?: Nullable<string>;
  block_number?: Nullable<number>;
  source?: Nullable<string>;
  symbol?: Nullable<string>;
  name?: Nullable<string>;
  decimals?: Nullable<number>;
}

export interface AddressNftHolding {
  token?: Nullable<string>;
  token_id?: Nullable<string>;
  standard?: Nullable<TokenStandard>;
  owner?: Nullable<string>;
  owned_since_block?: Nullable<number>;
  range_start?: Nullable<string>;
  range_end?: Nullable<string>;
  symbol?: Nullable<string>;
}

export interface AddressResponse {
  first_activity?: Nullable<{ block_number?: Nullable<number>; timestamp?: Nullable<number>; iso?: Nullable<string> }>;
  last_activity?: Nullable<{ block_number?: Nullable<number>; timestamp?: Nullable<number>; iso?: Nullable<string> }>;
  funded_by?: Nullable<{
    address?: Nullable<string>;
    block_number?: Nullable<number>;
    timestamp?: Nullable<number>;
    iso?: Nullable<string>;
  }>;
  address?: AddressInfo;
  native?: Nullable<NativeBalance>;
  counters?: AddressCounters;
  contract?: Nullable<ContractSummary>;
  tokens?: AddressTokenHolding[];
  nfts?: AddressNftHolding[];
}

export type AddressTab =
  | "transactions"
  | "internal"
  | "token-transfers"
  | "tokens"
  | "nfts"
  | "creations"
  | "logs";

/** Transaction page tabs; the "state" tab only renders when the node returns a diff. */
export type TxTab =
  | "overview"
  | "internal"
  | "logs"
  | "transfers"
  | "state"
  | "advanced";

/**
 * Rows of the address sub-resources. The contract in docs/api.md only pins the
 * internal-call row (`tx_hash`, `path`, `call_type`, `value`, `error`), so every
 * row type is permissive and columns show "—" when the field is absent.
 */
export type AddressTransactionRow = TransactionSummary;
export interface InternalCallRow {
  tx_hash?: Nullable<string>;
  path?: Nullable<string>;
  parent_path?: Nullable<string>;
  depth?: Nullable<number>;
  call_type?: Nullable<TraceCallType>;
  from?: Nullable<string>;
  to?: Nullable<string>;
  value?: Nullable<string>;
  error?: Nullable<string>;
  block_number?: Nullable<number>;
  created_address?: Nullable<string>;
}
export interface CreationRow {
  tx_hash?: Nullable<string>;
  contract?: Nullable<string>;
  factory?: Nullable<string>;
  succeeded?: Nullable<boolean>;
  block_number?: Nullable<number>;
  created_at_block?: Nullable<number>;
}

/* ------------------------------------------------------------------ tokens */

export interface TokenSummary {
  address?: Nullable<string>;
  standard?: Nullable<TokenStandard>;
  name?: Nullable<string>;
  symbol?: Nullable<string>;
  decimals?: Nullable<number>;
  total_supply?: Nullable<string>;
  metadata_state?: Nullable<MetadataState>;
  first_seen_block?: Nullable<number>;
}

export interface TokenDetection {
  /** Interface ids that answered true; older rows may still hold a boolean. */
  erc165?: string[] | boolean;
  evidence?: string[];
}

export interface TokenDetail extends TokenSummary {
  holder_count?: Nullable<number>;
  transfers_24h?: Nullable<number>;
  detection?: Nullable<TokenDetection>;
  confidence?: Nullable<string>;
}

export interface HolderRow {
  address?: Nullable<string>;
  balance?: Nullable<string>;
  source?: Nullable<string>;
  block_number?: Nullable<number>;
}

export interface SupplyInfo {
  value?: Nullable<string>;
  source?: Nullable<string>;
  block_number?: Nullable<number>;
}

export interface TokenDetailResponse {
  holder_count?: Nullable<number>;
  transfers_24h?: Nullable<number>;
  token?: TokenDetail;
  holders?: HolderRow[];
  supply?: Nullable<SupplyInfo>;
  transfers_count?: Nullable<number>;
}

/** A known DEX router the explorer names; listed by the API so the UI can
 *  show exactly what its DEX labels gate on. */
export interface KnownRouter {
  address?: Nullable<string>;
  name?: Nullable<string>;
  protocol?: Nullable<string>;
}

/**
 * One indexed transfer of this token whose transaction targeted a known
 * router. The API never infers a trade from amounts or patterns: no row
 * exists unless the router gating matched.
 */
export interface TokenDexRow {
  tx_hash?: Nullable<string>;
  block_number?: Nullable<number>;
  tx_index?: Nullable<number>;
  router?: Nullable<{ address?: Nullable<string>; name?: Nullable<string> }>;
  method?: Nullable<string>;
  method_signature?: Nullable<string>;
  kind?: Nullable<string>;
  from?: Nullable<string>;
  to?: Nullable<string>;
  amount?: Nullable<string>;
  token_id?: Nullable<string>;
  log_index?: Nullable<number>;
  batch_index?: Nullable<number>;
}

export interface TokenDexResponse {
  items?: TokenDexRow[];
  has_more?: boolean;
  known_routers?: KnownRouter[];
  note?: Nullable<string>;
}

/* -------------------------------------------------------------------- NFTs */

export interface NftItem {
  token?: Nullable<string>;
  token_id?: Nullable<string>;
  standard?: Nullable<TokenStandard>;
  owner?: Nullable<string>;
  owned_since_block?: Nullable<number>;
  ownership?: Nullable<string>;
  token_uri?: Nullable<string>;
  metadata_state?: Nullable<MetadataState>;
  range_start?: Nullable<string>;
  range_end?: Nullable<string>;
  /** ERC-1155 tokens can have several owners; the backend may send them here. */
  owners?: NftOwner[];
  /** Untrusted metadata JSON, only ever rendered as text. */
  metadata?: unknown;
}

export interface NftCollectionInfo {
  address?: Nullable<string>;
  name?: Nullable<string>;
  symbol?: Nullable<string>;
  standard?: Nullable<TokenStandard>;
  token_count?: Nullable<number>;
  metadata_state?: Nullable<MetadataState>;
}

export interface NftCollectionResponse {
  collection?: Nullable<NftCollectionInfo>;
  items?: NftItem[];
  tokens?: NftItem[];
  next_cursor?: Nullable<string>;
  has_more?: Nullable<boolean>;
  clamped?: Nullable<boolean>;
  note?: Nullable<string>;
}

export interface NftOwner {
  owner?: Nullable<string>;
  balance?: Nullable<string>;
  block_number?: Nullable<number>;
}

export interface NftDetailResponse {
  nft?: NftItem;
  owners?: NftOwner[];
  transfers?: TokenTransfer[];
}

/* --------------------------------------------------------------- contracts */

export interface ContractSummary {
  address?: Nullable<string>;
  delegation?: Nullable<string>;
  creator?: Nullable<string>;
  creation_tx_hash?: Nullable<string>;
  creation_block?: Nullable<number>;
  code_len?: Nullable<number>;
  code_hash?: Nullable<string>;
  verification?: Nullable<VerificationStatus>;
  match_type?: Nullable<string>;
  source_name?: Nullable<string>;
  source_code?: Nullable<string>;
  is_token?: Nullable<boolean>;
}

export interface ImmutableRef {
  start?: number;
  length?: number;
  observed?: string;
}

export interface ContractDetail extends ContractSummary {
  bytecode?: Nullable<string>;
  abi?: Nullable<unknown>;
  compiler_version?: Nullable<string>;
  compiler_settings?: Nullable<unknown>;
  library_links?: Nullable<unknown>;
  immutable_refs?: Nullable<unknown>;
  verified_at?: Nullable<string>;
}

export interface ProxyHistoryEntry {
  kind?: Nullable<string>;
  first_seen_block?: Nullable<number>;
  last_seen_block?: Nullable<number>;
  implementation?: Nullable<string>;
}

export interface ImplementationAbiInfo {
  address?: Nullable<string>;
  abi?: Nullable<unknown>;
  verification?: Nullable<VerificationStatus>;
}

export interface ProxyInfo {
  kind?: Nullable<string>;
  implementation?: Nullable<string>;
  beacon?: Nullable<string>;
  admin?: Nullable<string>;
  uups_candidate?: Nullable<boolean>;
  implementation_abi?: Nullable<ImplementationAbiInfo>;
  history?: ProxyHistoryEntry[];
}

export interface CreationAttempt {
  tx_hash?: Nullable<string>;
  factory?: Nullable<string>;
  succeeded?: Nullable<boolean>;
  block_number?: Nullable<number>;
}

export interface ContractDetailResponse {
  contract?: ContractDetail;
  proxy?: Nullable<ProxyInfo>;
  creations?: CreationAttempt[];
  is_token?: Nullable<boolean>;
}

/* -------------------------------------------------------------------- logs */

export interface LogSearchResponse extends ListEnvelope<LogEntry> {
  has_more?: Nullable<boolean>;
}

/* ------------------------------------------------------------------ search */

export type SearchResultType =
  | "address"
  | "transaction"
  | "block"
  | "token"
  | "block_number";

export interface AddressSearchResult {
  type: "address";
  address?: Nullable<string>;
  is_contract?: Nullable<boolean>;
}

export interface TransactionSearchResult {
  type: "transaction";
  hash?: Nullable<string>;
  block_number?: Nullable<number>;
}

export interface BlockSearchResult {
  type: "block";
  number?: Nullable<number>;
  hash?: Nullable<string>;
}

export interface TokenSearchResult {
  type: "token";
  address?: Nullable<string>;
  symbol?: Nullable<string>;
  name?: Nullable<string>;
  standard?: Nullable<TokenStandard>;
}

export interface BlockNumberSearchResult {
  type: "block_number";
  number?: Nullable<number>;
  hash?: Nullable<string>;
}

export type SearchResult =
  | AddressSearchResult
  | TransactionSearchResult
  | BlockSearchResult
  | TokenSearchResult
  | BlockNumberSearchResult;

export interface SearchResponse {
  query?: Nullable<string>;
  kind?: Nullable<string>;
  results?: SearchResult[];
}

/* -------------------------------------------------------------------- meta */

export interface MetaResponse {
  chain_label?: Nullable<string>;
  chain_id?: Nullable<number>;
  capabilities?: unknown;
}

/* ------------------------------------------------------------ live events */

export interface HeadEvent {
  number?: Nullable<number>;
  hash?: Nullable<string>;
  timestamp?: Nullable<number>;
}

export interface ReorgEvent {
  removed_from?: Nullable<number>;
  new_head?: Nullable<string>;
}
