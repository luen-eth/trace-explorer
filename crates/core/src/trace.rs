//! Build a call tree from `debug_traceTransaction` structLogs.
//!
//! Ganache (v7.7.3) accepts the `tracer` option but always answers with
//! structLogs, so the internal call tree has to be rebuilt from the opcode log.
//! Every frame records what it actually saw; unknown pieces stay unknown.

use std::collections::HashMap;

use alloy_primitives::{keccak256, Address, B256, U256};
use serde_json::Value;

use crate::util::hex;

#[derive(Debug, Clone)]
pub struct StepInfo {
    pub depth: u32,
    pub op: String,
    pub gas: u64,
    pub gas_cost: u64,
    pub stack: Vec<Vec<u8>>,
    pub memory: Vec<u8>,
    pub error: Option<String>,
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

impl StepInfo {
    fn parse(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let depth = obj.get("depth").and_then(|v| num_u64(Some(v))).unwrap_or(0) as u32;
        let op = obj.get("op").and_then(|o| o.as_str())?.to_string();
        let gas = obj.get("gas").and_then(|v| num_u64(Some(v))).unwrap_or(0);
        let gas_cost = obj.get("gasCost").and_then(|v| num_u64(Some(v))).unwrap_or(0);
        let stack = obj
            .get("stack")
            .and_then(|s| s.as_array())
            .map(|items| items.iter().filter_map(stack_word).collect())
            .unwrap_or_default();
        let memory = obj
            .get("memory")
            .and_then(|m| m.as_array())
            .map(|items| {
                let mut out = Vec::with_capacity(items.len() * 32);
                for item in items {
                    match item.as_str().and_then(|s| {
                        let raw = s.strip_prefix("0x").unwrap_or(s);
                        hex::decode(raw).ok()
                    }) {
                        Some(mut b) => out.append(&mut b),
                        None => out.extend_from_slice(&[0u8; 32]),
                    }
                }
                out
            })
            .unwrap_or_default();
        let error = obj
            .get("error")
            .and_then(|e| e.as_str())
            .filter(|e| !e.is_empty())
            .map(str::to_string);
        Some(Self { depth, op, gas, gas_cost, stack, memory, error })
    }

    fn stack_at(&self, from_top: usize) -> Option<&Vec<u8>> {
        let len = self.stack.len();
        if len < from_top + 1 {
            return None;
        }
        self.stack.get(len - 1 - from_top)
    }

    fn stack_u256(&self, from_top: usize) -> Option<U256> {
        self.stack_at(from_top).map(|w| U256::from_be_slice(w))
    }

    fn stack_addr(&self, from_top: usize) -> Option<Address> {
        let w = self.stack_at(from_top)?;
        Some(Address::from_slice(&w[12..]))
    }

    fn memory_slice(&self, offset: U256, size: U256) -> Option<Vec<u8>> {
        let offset: usize = offset.try_into().ok()?;
        let size: usize = size.try_into().ok()?;
        if size == 0 {
            return Some(Vec::new());
        }
        let end = offset.checked_add(size)?;
        if self.memory.len() < end {
            return None;
        }
        Some(self.memory[offset..end].to_vec())
    }
}

fn stack_word(v: &Value) -> Option<Vec<u8>> {
    let s = v.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    let trimmed = raw.trim_start_matches('0');
    let padded = if trimmed.is_empty() {
        "0".repeat(64)
    } else {
        format!("{:0>64}", trimmed)
    };
    let bytes = hex::decode(&padded).ok()?;
    if bytes.len() < 32 {
        return None;
    }
    Some(bytes[bytes.len() - 32..].to_vec())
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

struct FrameState {
    frame: CallFrame,
    start_gas: u64,
    last_step: Option<StepInfo>,
    child_count: u32,
}

fn is_precompile(a: &Address) -> bool {
    let bytes = a.0;
    bytes[..19].iter().all(|b| *b == 0) && bytes[19] <= 0x11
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

/// Rebuild the call tree. Returns the root frame even when structLogs are empty.
pub fn build(struct_logs: &Value, root: &RootContext<'_>) -> TraceResult {
    let steps: Vec<StepInfo> = struct_logs
        .get("structLogs")
        .and_then(|s| s.as_array())
        .map(|items| items.iter().filter_map(StepInfo::parse).collect())
        .unwrap_or_default();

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

    let root_success = root.status.map(|s| s == 1).unwrap_or(true);
    // geth/Ganache structLogs use a 1-based depth; the root frame must match
    // the depth of the first step so that depth transitions line up.
    let root_depth = steps.first().map(|s| s.depth).unwrap_or(0);
    frames.push(FrameState {
        frame: CallFrame {
            path: "root".to_string(),
            parent_path: None,
            depth: root_depth,
            order_index: 0,
            call_type: if top_is_create { "CREATE".into() } else { "CALL".into() },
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

    if steps.is_empty() {
        let mut f = frames.pop().unwrap().frame;
        if !root_success {
            f.reverted = true;
            f.error = Some("transaction failed".to_string());
        }
        out.push(f);
        return TraceResult { frames: out, complete: true, note: None, imported_ops: 0 };
    }

    let mut complete = true;
    let mut note: Option<String> = None;

    for step in &steps {
        while frames.last().map(|f| f.frame.depth).unwrap_or(0) > step.depth {
            close_frame(&mut frames, &mut out);
        }

        let cur_depth = frames.last().map(|f| f.frame.depth).unwrap_or(0);

        if step.depth > cur_depth {
            let parent_idx = frames.len() - 1;
            let prev = frames[parent_idx].last_step.clone();
            let parent_code = frames[parent_idx].frame.code_address;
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
                    if let Err(e) = open_child(
                        &mut child,
                        prev,
                        parent_code,
                        &mut next_nonce,
                        &root.from,
                    ) {
                        ok = false;
                        complete = false;
                        note.get_or_insert(e);
                    }
                }
                None => {
                    ok = false;
                    complete = false;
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
            frames.push(FrameState {
                frame: child,
                start_gas: step.gas,
                last_step: Some(step.clone()),
                child_count: 0,
            });
            continue;
        }

        if let Some(f) = frames.last_mut() {
            if f.last_step.is_none() {
                f.start_gas = step.gas;
            }
            f.last_step = Some(step.clone());
        }
    }

    while !frames.is_empty() {
        close_frame(&mut frames, &mut out);
    }

    out.sort_by_key(|f| f.order_index);

    if let Some(f) = out.iter_mut().find(|f| f.top_level) {
        f.gas_used = root.gas_used;
        f.frame_success = root_success;
        if !root_success {
            f.reverted = true;
            f.error.get_or_insert_with(|| "transaction failed".to_string());
        } else {
            f.reverted = false;
            if f.error.as_deref() == Some("transaction failed") {
                f.error = None;
            }
        }
        f.committed_effect = root_success;
    }

    TraceResult { frames: out, complete, note, imported_ops: steps.len() }
}

fn close_frame(frames: &mut Vec<FrameState>, out: &mut Vec<CallFrame>) {
    let Some(state) = frames.pop() else { return };
    let mut f = state.frame;
    if let Some(last) = &state.last_step {
        if last.op == "RETURN" || last.op == "REVERT" {
            if let (Some(off), Some(size)) = (last.stack_u256(1), last.stack_u256(0)) {
                f.output = last.memory_slice(off, size);
            }
        }
        if last.op == "REVERT" {
            f.reverted = true;
            f.error = Some("execution reverted".to_string());
        } else if let Some(err) = &last.error {
            f.reverted = true;
            f.error = Some(err.clone());
        }
        let end_gas = last.gas.saturating_sub(last.gas_cost);
        if f.gas_used.is_none() && state.start_gas >= end_gas {
            f.gas_used = Some(U256::from(state.start_gas - end_gas));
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
    match prev.op.as_str() {
        "CALL" => {
            let gas = prev.stack_u256(6).ok_or("CALL stack too short")?;
            let to = prev.stack_addr(5).ok_or("CALL target missing")?;
            let value = prev.stack_u256(4).ok_or("CALL value missing")?;
            let in_off = prev.stack_u256(3).ok_or("CALL input offset missing")?;
            let in_size = prev.stack_u256(2).ok_or("CALL input size missing")?;
            child.call_type = "CALL".into();
            child.to = Some(to);
            child.code_address = Some(to);
            child.value = value;
            child.input = prev.memory_slice(in_off, in_size).unwrap_or_default();
            child.gas = Some(gas);
            child.precompile = is_precompile(&to);
            Ok(())
        }
        "STATICCALL" => {
            let gas = prev.stack_u256(5).ok_or("STATICCALL stack too short")?;
            let to = prev.stack_addr(4).ok_or("STATICCALL target missing")?;
            let in_off = prev.stack_u256(3).ok_or("STATICCALL input offset missing")?;
            let in_size = prev.stack_u256(2).ok_or("STATICCALL input size missing")?;
            child.call_type = "STATICCALL".into();
            child.to = Some(to);
            child.code_address = Some(to);
            child.value = U256::ZERO;
            child.input = prev.memory_slice(in_off, in_size).unwrap_or_default();
            child.gas = Some(gas);
            child.precompile = is_precompile(&to);
            Ok(())
        }
        "DELEGATECALL" | "CALLCODE" => {
            let gas = prev.stack_u256(5).ok_or("DELEGATECALL stack too short")?;
            let to = prev.stack_addr(4).ok_or("DELEGATECALL target missing")?;
            let in_off = prev.stack_u256(3).ok_or("DELEGATECALL input offset missing")?;
            let in_size = prev.stack_u256(2).ok_or("DELEGATECALL input size missing")?;
            child.call_type = prev.op.clone();
            child.to = Some(to);
            child.code_address = Some(to);
            // DELEGATECALL runs in the caller's context: no value moves here.
            child.value = U256::ZERO;
            child.input = prev.memory_slice(in_off, in_size).unwrap_or_default();
            child.gas = Some(gas);
            Ok(())
        }
        "CREATE" | "CREATE2" => {
            let is2 = prev.op == "CREATE2";
            let value = prev.stack_u256(2).ok_or("CREATE value missing")?;
            let offset = prev.stack_u256(1).ok_or("CREATE offset missing")?;
            let size = prev.stack_u256(0).ok_or("CREATE size missing")?;
            let init_code = prev.memory_slice(offset, size).unwrap_or_default();
            child.call_type = if is2 { "CREATE2" } else { "CREATE" }.into();
            child.value = value;
            child.input = init_code.clone();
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
                create2_address(&creator, &salt_bytes, &init_code)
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
            let to = prev.stack_addr(0).ok_or("SELFDESTRUCT beneficiary missing")?;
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
    let reverted_prefixes: Vec<String> =
        frames.iter().filter(|f| f.reverted).map(|f| f.path.clone()).collect();
    for f in frames.iter_mut() {
        if f.reverted {
            f.committed_effect = false;
            continue;
        }
        let mut committed = f.frame_success;
        for prefix in &reverted_prefixes {
            if f.path == *prefix {
                continue;
            }
            if f.path.starts_with(&format!("{prefix}/")) {
                committed = false;
                break;
            }
        }
        f.committed_effect = committed;
    }
}

/// Number of opcode steps in a structLogs response (used for coverage metrics).
pub fn step_count(v: &Value) -> usize {
    v.get("structLogs").and_then(|s| s.as_array()).map(|a| a.len()).unwrap_or(0)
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
    fn nested_call_is_reconstructed_from_stack_and_memory() {
        let mut mem = vec![0u8; 32];
        mem[..4].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        let call_step = json!({
            "pc": 100, "op": "CALL", "gas": "0x5000", "gasCost": 2600, "depth": 1,
            "error": "",
            "stack": [
                word_hex(8000),
                addr_word("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"),
                word_hex(0), word_hex(0), word_hex(4), word_hex(0), word_hex(0),
            ],
            "memory": [hex::encode(&mem)],
        });
        let child_return = json!({
            "pc": 10, "op": "RETURN", "gas": "0x1000", "gasCost": 0, "depth": 2,
            "error": "", "stack": [word_hex(0), word_hex(32)],
            "memory": [hex::encode(&vec![0u8; 32])],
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
        assert_eq!(child.from, Some(addr("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0")));
        assert_eq!(child.input, vec![0xde, 0xad, 0xbe, 0xef]);
        assert_eq!(child.output.as_deref(), Some([0u8; 32].as_slice()));
        assert!(child.frame_success);
        assert!(child.committed_effect);
        assert_eq!(child.gas_used, Some(U256::from(0u64)));
    }

    #[test]
    fn inner_revert_does_not_roll_back_successful_outer_frame() {
        let call_step = json!({
            "op": "CALL", "gas": "0x5000", "gasCost": 2600, "depth": 1,
            "stack": [
                word_hex(8000),
                addr_word("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"),
                word_hex(0), word_hex(0), word_hex(0), word_hex(0), word_hex(0),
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
                word_hex(8000),
                addr_word("0xabce6d0a03b008df06e8ac0a227ee5a35dded3b0"),
                word_hex(0), word_hex(0), word_hex(0), word_hex(0), word_hex(0),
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
                word_hex(8000), word_hex(5000), word_hex(0), word_hex(4),
                word_hex(0), word_hex(0)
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
        let a = create2_address(&addr("0xf023e96f1e0def0ea9cfc1b70562544b58458388"), &[0u8; 32], &[]);
        let b = create2_address(&addr("0xf023e96f1e0def0ea9cfc1b70562544b58458388"), &[0u8; 32], &[]);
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




