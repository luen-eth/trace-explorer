//! Build a call tree from `debug_traceTransaction` structLogs.
//!
//! Ganache (v7.7.3) accepts the `tracer` option but always answers with
//! structLogs, so the internal call tree has to be rebuilt from the opcode log.
//! Every frame records what it actually saw; unknown pieces stay unknown.

use std::collections::HashMap;

use alloy_primitives::{keccak256, Address, B256, U256};
use serde_json::Value;

use crate::util::hex;

// Keep a view into the RPC response. Most opcodes never need a single
// word of stack or memory. Decode just the operands of frame boundaries.
#[derive(Debug, Clone, Copy)]
struct StepInfo<'a> {
    depth: u32,
    op: &'a str,
    gas: u64,
    gas_cost: u64,
    raw: &'a Value,
    error: Option<&'a str>,
}

fn num_u64(v: Option<&Value>) -> Option<u64> {
    let v = v?;
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    let s = v.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(raw, 16).ok()
}

impl<'a> StepInfo<'a> {
    fn parse(raw: &'a Value) -> Option<Self> {
        let obj = raw.as_object()?;
        Some(Self {
            depth: num_u64(obj.get("depth"))?.try_into().ok()?,
            op: obj.get("op")?.as_str()?,
            gas: num_u64(obj.get("gas")).unwrap_or(0),
            gas_cost: num_u64(obj.get("gasCost")).unwrap_or(0),
            raw,
            error: obj
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty()),
        })
    }

    // structLogs is bottom-to-top. Never filter invalid words out of the
    // array: doing so would shift every operand below the malformed one.
    fn stack_u256(&self, from_top: usize) -> Option<U256> {
        let words = self.raw.get("stack")?.as_array()?;
        let word = words
            .get(words.len().checked_sub(from_top + 1)?)?
            .as_str()?;
        let digits = word.strip_prefix("0x").unwrap_or(word);
        if digits.is_empty() || digits.len() > 64 {
            return None;
        }
        U256::from_str_radix(digits, 16).ok()
    }

    fn stack_addr(&self, from_top: usize) -> Option<Address> {
        let bytes = self.stack_u256(from_top)?.to_be_bytes::<32>();
        Some(Address::from_slice(&bytes[12..]))
    }

    fn memory_slice(&self, offset: U256, size: U256) -> Option<Vec<u8>> {
        if size.is_zero() {
            return Some(Vec::new());
        }
        let offset: usize = offset.try_into().ok()?;
        let size: usize = size.try_into().ok()?;
        let end = offset.checked_add(size)?;
        let memory = self.raw.get("memory")?.as_array()?;
        let words = memory.get(offset / 32..end.div_ceil(32))?;
        let mut bytes = Vec::with_capacity(size);
        let mut skip = offset % 32;
        for word in words {
            let word = word.as_str()?;
            let digits = word.strip_prefix("0x").unwrap_or(word);
            if digits.len() != 64 {
                return None;
            }
            let take = (32 - skip).min(size - bytes.len());
            let part = digits.get(2 * skip..2 * (skip + take))?;
            bytes.extend(hex::decode(part).ok()?);
            skip = 0;
        }
        Some(bytes)
    }
}

#[derive(Debug, Clone)]
pub struct CallFrame {
    pub path: String,
    pub parent_path: Option<String>,
    pub depth: u32,
    /// Discovery order across the whole trace, not the order inside a parent.
    pub order_index: u32,
    pub call_type: String,
    pub from: Option<Address>,
    pub to: Option<Address>,
    pub code_address: Option<Address>,
    pub value: U256,
    pub input: Vec<u8>,
    pub output: Option<Vec<u8>>,
    pub gas: Option<U256>,
    pub gas_used: Option<U256>,
    pub error: Option<String>,
    pub reverted: bool,
    pub frame_success: bool,
    pub committed_effect: bool,
    pub created_address: Option<Address>,
    pub precompile: bool,
    pub top_level: bool,
}

#[derive(Debug, Clone)]
pub struct TraceResult {
    pub frames: Vec<CallFrame>,
    pub complete: bool,
    pub note: Option<String>,
    pub imported_ops: usize,
}

pub struct RootContext<'a> {
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub input: &'a [u8],
    pub gas_limit: U256,
    pub gas_used: Option<U256>,
    pub status: Option<u16>,
    pub nonce: U256,
}

struct FrameState<'a> {
    // A delegate call changes the code, but keeps the caller's account.
    account: Option<Address>,
    frame: CallFrame,
    start_gas: u64,
    last_step: Option<StepInfo<'a>>,
    child_count: u32,
}

fn is_precompile(a: &Address) -> bool {
    let bytes = a.0;
    bytes[..19].iter().all(|b| *b == 0) && (1..=0x11).contains(&bytes[19])
}

pub fn create_address_rlp(sender: &Address, nonce: &U256) -> Address {
    let nonce_bytes = {
        let buf = nonce.to_be_bytes::<32>();
        let start = buf.iter().position(|b| *b != 0).unwrap_or(32);
        buf[start..].to_vec()
    };
    // RLP-encode the nonce on its own so the payload length below is the real
    // byte count: a single byte in [0x00, 0x7f] is its own encoding (no prefix),
    // a longer or high byte gets a 0x80+len prefix, and the empty string is 0x80.
    let mut nonce_rlp = Vec::with_capacity(nonce_bytes.len() + 1);
    if nonce_bytes.is_empty() {
        nonce_rlp.push(0x80);
    } else if nonce_bytes.len() == 1 && nonce_bytes[0] < 0x80 {
        nonce_rlp.push(nonce_bytes[0]);
    } else {
        nonce_rlp.push(0x80 + nonce_bytes.len() as u8);
        nonce_rlp.extend_from_slice(&nonce_bytes);
    }
    // The list payload is the 20-byte sender string plus the encoded nonce.
    let mut payload = Vec::with_capacity(1 + 20 + nonce_rlp.len());
    payload.push(0x80 + 20);
    payload.extend_from_slice(sender.as_slice());
    payload.extend_from_slice(&nonce_rlp);
    // The list header must describe the payload's actual length; computing it
    // from the pieces instead of the buffer silently mis-sized every nonce in
    // [0x01, 0x7f] and produced the wrong contract address for them.
    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(0xc0 + payload.len() as u8);
    out.extend_from_slice(&payload);
    let h = keccak256(&out);
    Address::from_slice(&h[12..])
}

pub fn create2_address(sender: &Address, salt: &[u8], init_code: &[u8]) -> Address {
    let mut buf = Vec::with_capacity(1 + 20 + 32 + 32);
    buf.push(0xff);
    buf.extend_from_slice(sender.as_slice());
    let mut salt_be = [0u8; 32];
    let take = salt.len().min(32);
    salt_be[32 - take..].copy_from_slice(&salt[salt.len() - take..]);
    buf.extend_from_slice(&salt_be);
    buf.extend_from_slice(keccak256(init_code).as_slice());
    let h = keccak256(&buf);
    Address::from_slice(&h[12..])
}

/// Rebuild the tree only when the transaction outcome is known. An empty
/// opcode list is valid for a simple transfer with a known outcome.
pub fn build(struct_logs: &Value, root: &RootContext<'_>) -> TraceResult {
    let raw = struct_logs.get("structLogs").and_then(Value::as_array);
    let logs = raw.map(Vec::as_slice).unwrap_or_default();
    let mut steps = logs.iter().filter_map(StepInfo::parse).peekable();
    let mut imported_ops = 0;
    let mut note = raw
        .is_none()
        .then(|| "missing or invalid structLogs".to_string());
    let top_is_create = root.to.is_none();
    let mut next_nonce: HashMap<Address, U256> = HashMap::new();
    next_nonce.insert(root.from, root.nonce);
    let mut frames: Vec<FrameState> = Vec::new();
    let mut out: Vec<CallFrame> = Vec::new();
    let mut seq: u32 = 1;

    let top_created = top_is_create.then(|| {
        let nonce = next_nonce.entry(root.from).or_insert(root.nonce);
        let addr = create_address_rlp(&root.from, nonce);
        *nonce = nonce.saturating_add(U256::from(1u8));
        addr
    });

    // Pre-Byzantium receipts contain a state root instead of a status bit.
    // Use the tracer's explicit verdict if available. Never publish guessed effects.
    let Some(root_success) = root.status.map(|s| s == 1).or_else(|| {
        struct_logs
            .get("failed")
            .and_then(Value::as_bool)
            .map(|failed| !failed)
    }) else {
        return TraceResult {
            frames: Vec::new(),
            complete: false,
            note: Some("missing transaction outcome in receipt and trace".into()),
            imported_ops: 0,
        };
    };
    // geth/Ganache structLogs use a 1-based depth; the root frame must match
    // the depth of the first step so that depth transitions line up.
    let root_depth = steps.peek().map(|s| s.depth).unwrap_or(0);
    frames.push(FrameState {
        account: root.to.or(top_created),
        frame: CallFrame {
            path: "root".to_string(),
            parent_path: None,
            depth: root_depth,
            order_index: 0,
            call_type: if top_is_create {
                "CREATE".into()
            } else {
                "CALL".into()
            },
            from: Some(root.from),
            to: root.to,
            code_address: root.to,
            value: root.value,
            input: root.input.to_vec(),
            output: None,
            gas: Some(root.gas_limit),
            gas_used: root.gas_used,
            error: None,
            reverted: false,
            frame_success: root_success,
            committed_effect: root_success,
            created_address: top_created,
            precompile: root.to.map(|t| is_precompile(&t)).unwrap_or(false),
            top_level: true,
        },
        start_gas: 0,
        last_step: None,
        child_count: 0,
    });

    for step in steps {
        imported_ops += 1;
        if step.depth < root_depth {
            note.get_or_insert_with(|| "opcode depth fell below the root".into());
            break;
        }
        while frames.last().is_some_and(|f| f.frame.depth > step.depth) {
            close_frame(&mut frames, &mut out, Some(&step), &mut note);
        }

        let cur_depth = frames.last().map(|f| f.frame.depth).unwrap_or(0);

        if step.depth > cur_depth {
            let parent_idx = frames.len() - 1;
            if step.depth != cur_depth + 1 {
                note.get_or_insert_with(|| "opcode depth skipped a frame".into());
                break;
            }
            let prev = frames[parent_idx].last_step;
            let parent_code = frames[parent_idx].account;
            let parent_from = frames[parent_idx].frame.from;
            let parent_path = frames[parent_idx].frame.path.clone();
            let order = seq;
            seq += 1;

            let mut child = CallFrame {
                path: format!("{parent_path}/{}", frames[parent_idx].child_count),
                parent_path: Some(parent_path),
                depth: step.depth,
                order_index: order,
                call_type: "CALL".into(),
                from: parent_code.or(parent_from),
                to: None,
                code_address: None,
                value: U256::ZERO,
                input: Vec::new(),
                output: None,
                gas: None,
                gas_used: None,
                error: None,
                reverted: false,
                frame_success: true,
                committed_effect: true,
                created_address: None,
                precompile: false,
                top_level: false,
            };

            let mut ok = true;
            match &prev {
                Some(prev) => {
                    if let Err(e) =
                        open_child(&mut child, prev, parent_code, &mut next_nonce, &root.from)
                    {
                        ok = false;
                        note.get_or_insert(e);
                    }
                }
                None => {
                    ok = false;
                    note.get_or_insert_with(|| {
                        "depth increased without a preceding call instruction".to_string()
                    });
                }
            }
            frames[parent_idx].child_count += 1;
            if !ok {
                child.error = Some("internal call could not be reconstructed".to_string());
                child.frame_success = false;
                child.committed_effect = false;
            }
            let account = match child.call_type.as_str() {
                "DELEGATECALL" | "CALLCODE" => parent_code,
                _ => child.to,
            };
            frames.push(FrameState {
                account,
                frame: child,
                start_gas: step.gas,
                last_step: Some(step),
                child_count: 0,
            });
            continue;
        }

        if let Some(f) = frames.last_mut() {
            if f.last_step.is_none() {
                f.start_gas = step.gas;
            }
            f.last_step = Some(step);
        }
    }

    while !frames.is_empty() {
        close_frame(&mut frames, &mut out, None, &mut note);
    }

    out.sort_by_key(|f| f.order_index);

    if let Some(f) = out.iter_mut().find(|f| f.top_level) {
        f.gas_used = root.gas_used;
        f.frame_success = root_success;
        if !root_success {
            f.reverted = true;
            f.error
                .get_or_insert_with(|| "transaction failed".to_string());
        } else {
            f.reverted = false;
            if f.error.as_deref() == Some("transaction failed") {
                f.error = None;
            }
        }
        f.committed_effect = root_success;
    }

    if imported_ops != logs.len() {
        note.get_or_insert_with(|| "malformed opcode step".into());
    }
    TraceResult {
        frames: out,
        complete: note.is_none(),
        note,
        imported_ops,
    }
}

fn close_frame(
    frames: &mut Vec<FrameState<'_>>,
    out: &mut Vec<CallFrame>,
    resumed: Option<&StepInfo<'_>>,
    note: &mut Option<String>,
) {
    let Some(state) = frames.pop() else { return };
    let mut f = state.frame;
    if let Some(last) = &state.last_step {
        if last.op == "RETURN" || last.op == "REVERT" {
            f.output = last
                .stack_u256(0)
                .zip(last.stack_u256(1))
                .and_then(|(off, size)| last.memory_slice(off, size));
            if f.output.is_none() {
                note.get_or_insert_with(|| "missing or malformed return memory".into());
            }
        }
        if last.op == "REVERT" {
            f.reverted = true;
            f.error = Some("execution reverted".to_string());
        } else if let Some(err) = &last.error {
            f.reverted = true;
            f.error = Some((*err).to_owned());
        }
        let end_gas = last.gas.saturating_sub(last.gas_cost);
        if f.gas_used.is_none() && state.start_gas >= end_gas {
            f.gas_used = Some(U256::from(state.start_gas - end_gas));
        }
    }
    // CREATE returns the deployed address on the parent's resumed stack.
    // A contract's nonce may predate this transaction.
    if matches!(f.call_type.as_str(), "CREATE" | "CREATE2") && !f.top_level {
        if let Some(address) = resumed
            .filter(|s| s.depth + 1 == f.depth)
            .and_then(|s| s.stack_addr(0))
        {
            if address.is_zero() {
                f.reverted = true;
                f.error
                    .get_or_insert_with(|| "contract creation failed".to_owned());
            } else {
                f.created_address = Some(address);
                f.to = Some(address);
                f.code_address = Some(address);
            }
        }
    }
    if f.path.is_empty() {
        f.path = format!("unknown-{}", f.order_index);
    }
    f.frame_success = !f.reverted && f.error.is_none();
    out.push(f);
}

fn open_child(
    child: &mut CallFrame,
    prev: &StepInfo,
    parent_code: Option<Address>,
    next_nonce: &mut HashMap<Address, U256>,
    tx_from: &Address,
) -> Result<(), String> {
    let creator = parent_code.unwrap_or(*tx_from);
    match prev.op {
        "CALL" | "CALLCODE" | "STATICCALL" | "DELEGATECALL" => {
            let has_value = matches!(prev.op, "CALL" | "CALLCODE");
            let input = if has_value { 3 } else { 2 };
            child.call_type = prev.op.to_owned();
            let gas = prev.stack_u256(0).ok_or("missing call gas")?;
            let to = prev.stack_addr(1).ok_or("missing call target")?;
            let value = if has_value {
                prev.stack_u256(2).ok_or("missing call value")?
            } else {
                U256::ZERO
            };
            let offset = prev.stack_u256(input).ok_or("missing input offset")?;
            let size = prev.stack_u256(input + 1).ok_or("missing input size")?;
            child.to = Some(to);
            child.code_address = Some(to);
            // CALLCODE runs in the caller's account and transfers no funds.
            child.value = if prev.op == "CALL" { value } else { U256::ZERO };
            child.gas = Some(gas);
            child.precompile = is_precompile(&to);
            child.input = prev
                .memory_slice(offset, size)
                .ok_or("missing or malformed call memory")?;
            Ok(())
        }
        "CREATE" | "CREATE2" => {
            let is2 = prev.op == "CREATE2";
            child.call_type = prev.op.to_owned();
            let value = prev.stack_u256(0).ok_or("CREATE value missing")?;
            let offset = prev.stack_u256(1).ok_or("CREATE offset missing")?;
            let size = prev.stack_u256(2).ok_or("CREATE size missing")?;
            child.value = value;
            child.input = prev
                .memory_slice(offset, size)
                .ok_or("CREATE init code missing")?;
            let nonce = next_nonce.entry(creator).or_insert_with(|| {
                if creator == *tx_from {
                    U256::ZERO
                } else {
                    U256::from(1u8)
                }
            });
            let created = if is2 {
                let salt = prev.stack_u256(3).ok_or("CREATE2 salt missing")?;
                let salt_bytes = salt.to_be_bytes::<32>();
                create2_address(&creator, &salt_bytes, &child.input)
            } else {
                create_address_rlp(&creator, nonce)
            };
            *nonce = nonce.saturating_add(U256::from(1u8));
            child.created_address = Some(created);
            child.to = Some(created);
            child.code_address = Some(created);
            Ok(())
        }
        "SELFDESTRUCT" => {
            let to = prev
                .stack_addr(0)
                .ok_or("SELFDESTRUCT beneficiary missing")?;
            child.call_type = "SELFDESTRUCT".into();
            child.to = Some(to);
            child.value = U256::ZERO;
            Ok(())
        }
        other => Err(format!("{other} enters a frame that cannot be typed")),
    }
}

/// A successful inner call inside a reverted outer call did not persist: mark
/// the whole reverted subtree as not committed.
pub fn apply_commit_semantics(frames: &mut [CallFrame]) {
    // Frames are emitted in discovery order. Keep only the active ancestry
    // instead of comparing every frame with every reverted path.
    let mut parents: Vec<(u32, bool)> = Vec::new();
    for frame in frames {
        while parents
            .last()
            .is_some_and(|(depth, _)| *depth >= frame.depth)
        {
            parents.pop();
        }
        frame.committed_effect = frame.frame_success
            && !frame.reverted
            && parents.last().is_none_or(|(_, committed)| *committed);
        parents.push((frame.depth, frame.committed_effect));
    }
}

/// Number of opcode steps in a structLogs response (used for coverage metrics).
pub fn step_count(v: &Value) -> usize {
    v.get("structLogs")
        .and_then(|s| s.as_array())
        .map(|a| a.len())
        .unwrap_or(0)
}

pub fn hash_hex(h: &B256) -> String {
    format!("0x{}", hex::encode(h.as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn addr(s: &str) -> Address {
        crate::util::parse_address(s).unwrap()
    }

    fn ctx_failed<'a>(input: &'a [u8]) -> RootContext<'a> {
        let mut c = ctx(input);
        c.status = Some(0);
        c
    }

    fn ctx<'a>(input: &'a [u8]) -> RootContext<'a> {
        RootContext {
            from: addr("0xf023e96f1e0def0ea9cfc1b70562544b58458388"),
            to: Some(addr("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0")),
            value: U256::ZERO,
            input,
            gas_limit: U256::from(100_000u64),
            gas_used: Some(U256::from(50_000u64)),
            status: Some(1),
            nonce: U256::from(3u8),
        }
    }

    fn word_hex(v: u64) -> String {
        format!("{v:064x}")
    }

    fn addr_word(a: &str) -> String {
        format!("{}{}", "0".repeat(24), a.trim_start_matches("0x"))
    }

    #[test]
    fn historical_receipt_needs_an_explicit_trace_outcome() {
        let mut root = ctx(&[]);
        root.status = None;
        for failed in [true, false] {
            let result = build(&json!({"structLogs": [], "failed": failed}), &root);
            assert!(result.complete);
            assert_eq!(result.frames[0].committed_effect, !failed);
        }
        let unknown = build(&json!({"structLogs": []}), &root);
        assert!(!unknown.complete);
        assert!(unknown.frames.is_empty());
    }

    #[test]
    fn nested_call_is_reconstructed_from_stack_and_memory() {
        let mut mem = vec![0u8; 32];
        mem[..4].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        let call_step = json!({
            "pc": 100, "op": "CALL", "gas": "0x5000", "gasCost": 2600, "depth": 1,
            "error": "",
            "stack": [
                word_hex(0), word_hex(0), word_hex(4), word_hex(0), word_hex(0),
                addr_word("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"),
                word_hex(8000),
            ],
            "memory": [hex::encode(&mem)],
        });
        let child_return = json!({
            "pc": 10, "op": "RETURN", "gas": "0x1000", "gasCost": 0, "depth": 2,
            "error": "", "stack": [word_hex(32), word_hex(0)],
            "memory": [hex::encode(&[0u8; 32])],
        });
        let after = json!({
            "pc": 103, "op": "STOP", "gas": "0x4e20", "gasCost": 0, "depth": 1,
            "error": "", "stack": [], "memory": [hex::encode(&mem)],
        });
        let logs = json!({"structLogs": [call_step, child_return, after]});
        let res = build(&logs, &ctx(&[]));
        assert!(res.complete, "note: {:?}", res.note);
        let root = res.frames.iter().find(|f| f.top_level).unwrap();
        assert_eq!(root.call_type, "CALL");
        assert_eq!(root.gas_used, Some(U256::from(50_000u64)));
        let child = res.frames.iter().find(|f| f.path == "root/0").unwrap();
        assert_eq!(child.call_type, "CALL");
        assert_eq!(
            child.from,
            Some(addr("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"))
        );
        assert_eq!(child.input, vec![0xde, 0xad, 0xbe, 0xef]);
        assert_eq!(child.output.as_deref(), Some([0u8; 32].as_slice()));
        assert!(child.frame_success);
        assert!(child.committed_effect);
        assert_eq!(child.gas_used, Some(U256::from(0u64)));
    }

    #[test]
    fn ganache_self_call_decodes_real_stack_and_return_data() {
        // Ganache CALL and RETURN operands from FixtureNested.outerRevertAfterSuccess().
        // The final REVERT uses a short cross-word slice to exercise unaligned offsets.
        // 0x80 is the input offset, 0x24 its byte count, and the call has zero value.
        let target = "0x5b9b42d6e4b2e4bf8d42eba32d46918e10899b66";
        let mut context = ctx_failed(&[]);
        context.to = Some(addr(target));
        let logs = json!({"structLogs":[
            {"depth":1,"op":"CALL","gas":"0x2d733e",
             "stack":["20","80","24","80","0",addr_word(target),"2d733e"],
             "memory":[word_hex(0),word_hex(0),word_hex(128),word_hex(0),
                       format!("80972a7d{}", "00".repeat(28)),format!("00000005{}", "00".repeat(28))]},
            {"depth":2,"op":"RETURN","stack":["80972a7d","20","80"],
             "memory":[word_hex(0), word_hex(0),word_hex(128),word_hex(0),word_hex(6)]},
            {"depth":1,"op":"REVERT","stack":["04","1e"],
             "memory":[format!("{}08c3","00".repeat(30)), format!("79a0{}", "00".repeat(30))]}
        ]});
        let mut result = build(&logs, &context);
        apply_commit_semantics(&mut result.frames);
        assert!(result.complete);
        let child = &result.frames[1];
        assert_eq!(child.to, context.to);
        assert_eq!(child.gas, Some(U256::from(0x2d733eu64)));
        assert_eq!(child.value, U256::ZERO);
        assert_eq!(
            hex::encode(&child.input),
            format!("80972a7d{}", word_hex(5))
        );
        assert_eq!(
            child.output.as_deref(),
            Some(U256::from(6).to_be_bytes::<32>().as_slice())
        );
        assert_eq!(result.frames[0].output, Some(vec![8, 195, 121, 160]));
        assert!(child.frame_success && !child.committed_effect);
    }

    #[test]
    fn calls_with_and_without_value_use_distinct_input_slots() {
        for op in ["STATICCALL", "CALLCODE", "CALL", "DELEGATECALL"] {
            let mut stack = vec!["0", "0", "2", "1"];
            if matches!(op, "CALLCODE" | "CALL") {
                stack.push("7");
            }
            stack.extend(["1234", "abcd"]);
            let logs = json!({"structLogs":[
                {"op":op,"depth":1,"stack":stack,"memory":[format!("00cafe{}","00".repeat(29))]},
                {"op":"STOP","depth":2}
            ]});
            let result = build(&logs, &ctx(&[]));
            assert!(result.complete);
            let f = &result.frames[1];
            assert_eq!(f.input, vec![0xca, 0xfe]);
            assert_eq!(f.value, U256::from(if op == "CALL" { 7 } else { 0 }));
            assert_eq!(f.gas, Some(U256::from(0xabcd)));
            assert_eq!(f.to, Some(addr("0000000000000000000000000000000000001234")));
        }
    }

    #[test]
    fn create_reads_init_code_and_trusts_returned_address() {
        let deployed = "1111111111111111111111111111111111111111";
        let logs = json!({"structLogs":[
            {"op":"CREATE","depth":1,"stack":["2","1","a"],"memory":[format!("00cafe{}","00".repeat(29))]},
            {"op":"STOP","depth":2},
            {"op":"STOP","depth":1,"stack":[addr_word(deployed)]}
        ]});
        let res = build(&logs, &ctx(&[]));
        assert_eq!(res.frames[1].created_address, Some(addr(deployed)));
        assert_eq!(res.frames[1].value, U256::from(10));
        assert_eq!(res.frames[1].input, vec![0xca, 0xfe]);
        let logs = json!({"structLogs":[
            {"op":"CREATE2","depth":1,"stack":["3","2","1","a"],"memory":[format!("00cafe{}","00".repeat(29))]},
            {"op":"STOP","depth":2}
        ]});
        let res = build(&logs, &ctx(&[]));
        let predicted = create2_address(&ctx(&[]).to.unwrap(), &[3], &[0xca, 0xfe]);
        assert_eq!(res.frames[1].created_address, Some(predicted));
    }

    #[test]
    fn malformed_steps_cannot_shift_operands_or_pop_the_root() {
        let logs = json!({"structLogs":[
            {"op":"CALL","depth":1,"stack":["0","0","0","0","0","1","invalid","2"]},
            {"op":"STOP","depth":2},
            {"op":"STOP","depth":0}
        ]});
        let res = build(&logs, &ctx(&[]));
        assert!(!res.complete);
        assert_eq!(res.frames[1].to, None);
        assert!(!build(&json!({"structLogs":[{}]}), &ctx(&[])).complete);
    }

    #[test]
    fn sibling_success_survives_a_reverted_subtree() {
        let logs = json!({"structLogs":[
            {"op":"CALL","depth":1,"stack":["0","0","0","0","0","1","2"]},
            {"op":"CALL","depth":2,"stack":["0","0","0","0","0","1","2"]},
            {"op":"STOP","depth":3},
            {"op":"REVERT","depth":2,"stack":["0","0"]},
            {"op":"CALL","depth":1,"stack":["0","0","0","0","0","1","2"]},
            {"op":"STOP","depth":2}
        ]});
        let mut res = build(&logs, &ctx(&[]));
        apply_commit_semantics(&mut res.frames);
        assert_eq!(
            res.frames
                .iter()
                .map(|f| f.committed_effect)
                .collect::<Vec<_>>(),
            [true, false, false, true]
        );
    }

    #[test]
    fn inner_revert_does_not_roll_back_successful_outer_frame() {
        let call_step = json!({
            "op": "CALL", "gas": "0x5000", "gasCost": 2600, "depth": 1,
            "stack": [
                word_hex(0), word_hex(0), word_hex(0), word_hex(0), word_hex(0),
                addr_word("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"),
                word_hex(8000),
            ], "memory": [], "pc": 1
        });
        let child_revert = json!({
            "op": "REVERT", "gas": "0x1000", "gasCost": 0, "depth": 2,
            "error": "", "stack": [word_hex(0), word_hex(0)], "memory": [], "pc": 2
        });
        let after = json!({"op": "STOP", "gas": "0x4e20", "gasCost": 0, "depth": 1, "stack": [], "memory": [], "pc": 3});
        let logs = json!({"structLogs": [call_step, child_revert, after]});
        let mut res = build(&logs, &ctx(&[]));
        apply_commit_semantics(&mut res.frames);
        let root = res.frames.iter().find(|f| f.top_level).unwrap();
        assert!(root.frame_success);
        let child = res.frames.iter().find(|f| f.path == "root/0").unwrap();
        assert!(!child.frame_success);
        assert!(!child.committed_effect);
    }

    #[test]
    fn outer_revert_rolls_back_inner_success() {
        let call_step = json!({
            "op": "CALL", "gas": "0x5000", "gasCost": 200, "depth": 1,
            "stack": [
                word_hex(0), word_hex(0), word_hex(0), word_hex(0), word_hex(0),
                addr_word("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"),
                word_hex(8000),
            ], "memory": [], "pc": 1
        });
        let child_return = json!({
            "op": "RETURN", "gas": "0x1000", "gasCost": 0, "depth": 2,
            "stack": [word_hex(0), word_hex(0)], "memory": [], "pc": 2
        });
        let outer_revert = json!({
            "op": "REVERT", "gas": "0x10", "gasCost": 0, "depth": 1,
            "error": "", "stack": [word_hex(0), word_hex(0)], "memory": [], "pc": 3
        });
        let logs = json!({"structLogs": [call_step, child_return, outer_revert]});
        let mut res = build(&logs, &ctx_failed(&[]));
        apply_commit_semantics(&mut res.frames);
        let inner = res.frames.iter().find(|f| f.path == "root/0").unwrap();
        assert!(inner.frame_success);
        assert!(!inner.committed_effect);
    }

    #[test]
    fn delegatecall_value_is_not_a_transfer() {
        let call_step = json!({
            "op": "DELEGATECALL", "gas": "0x5000", "gasCost": 100, "depth": 1,
            "stack": [
                word_hex(0), word_hex(0), word_hex(0), word_hex(4),
                word_hex(5000), word_hex(8000)
            ], "memory": [], "pc": 1
        });
        let child = json!({"op": "STOP", "gas": "0x1000", "gasCost": 0, "depth": 2, "stack": [], "memory": [], "pc": 2});
        let logs = json!({"structLogs": [call_step, child]});
        let res = build(&logs, &ctx(&[]));
        let f = res.frames.iter().find(|f| f.path == "root/0").unwrap();
        assert_eq!(f.call_type, "DELEGATECALL");
        assert_eq!(f.value, U256::ZERO);
    }

    #[test]
    fn create2_address_is_deterministic() {
        let a = create2_address(
            &addr("0xf023e96f1e0def0ea9cfc1b70562544b58458388"),
            &[0u8; 32],
            &[],
        );
        let b = create2_address(
            &addr("0xf023e96f1e0def0ea9cfc1b70562544b58458388"),
            &[0u8; 32],
            &[],
        );
        assert_eq!(a, b);
    }

    #[test]
    fn create_address_matches_the_receipt_for_a_small_nonce() {
        // Ground truth from a real deployment on the devnet: the transaction
        // from 0xf39f…2266 with nonce 31 (a single byte < 0x80) produced the
        // contract at 0xc3e5…690 per its receipt. The RLP list header must be
        // sized from the actual payload; an off-by-one there silently mis-sized
        // every nonce in [0x01, 0x7f].
        let sender = addr("0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266");
        assert_eq!(
            create_address_rlp(&sender, &U256::from(31u8)),
            addr("0xc3e53f4d16ae77db1c982e75a937b9f60fe63690")
        );
    }

    #[test]
    fn create_address_nonce_zero_uses_the_empty_string_encoding() {
        // Nonce 0 is the RLP empty string (0x80), not a leading-zero byte.
        let sender = addr("0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266");
        let zero = create_address_rlp(&sender, &U256::ZERO);
        // A nonce of 1 must differ from 0, and the high-nonce path must also
        // differ from both: the three encodings are distinct.
        let one = create_address_rlp(&sender, &U256::from(1u8));
        let big = create_address_rlp(&sender, &U256::from(128u8));
        assert_ne!(zero, one);
        assert_ne!(one, big);
        assert_ne!(zero, big);
    }

    #[test]
    fn empty_struct_logs_still_yields_the_root_frame() {
        let logs = json!({"structLogs": []});
        let res = build(&logs, &ctx(&[0x01]));
        assert_eq!(res.frames.len(), 1);
        assert!(res.frames[0].top_level);
        assert!(res.frames[0].frame_success);
    }

    #[test]
    fn unparsable_frame_is_marked_incomplete_not_faked() {
        let call_step = json!({"op": "CALL", "gas": "0x10", "gasCost": 1, "depth": 1, "stack": [word_hex(0)], "memory": [], "pc": 1});
        let child = json!({"op": "STOP", "gas": "0x10", "gasCost": 0, "depth": 2, "stack": [], "memory": [], "pc": 2});
        let logs = json!({"structLogs": [call_step, child]});
        let res = build(&logs, &ctx(&[]));
        assert!(!res.complete);
        assert!(res.note.is_some());
    }
}
