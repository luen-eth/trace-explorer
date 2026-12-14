//! Measure frame reconstruction on a saved debug_traceTransaction result.
//! JSON parsing, RPC latency and database writes are outside the timed loop.
use std::hint::black_box;
use std::time::Instant;

use alloy_primitives::{Address, U256};
use explorer_core::trace::{apply_commit_semantics, build, RootContext};
use serde_json::Value;

fn main() -> anyhow::Result<()> {
    let path = std::env::args()
        .nth(1)
        .expect("pass a structLogs JSON file");
    let status = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "1".into())
        .parse::<u16>()?;
    anyhow::ensure!(status <= 1, "receipt status must be 0 or 1");
    let logs: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let root = RootContext {
        from: Address::repeat_byte(1),
        to: Some(Address::repeat_byte(2)),
        value: U256::ZERO,
        input: &[],
        gas_limit: U256::from(3_000_000u64),
        gas_used: None,
        status: Some(status),
        nonce: U256::ZERO,
    };
    let mut samples = Vec::new();
    let replay = || {
        let mut result = build(black_box(&logs), &root);
        apply_commit_semantics(&mut result.frames);
        black_box(result)
    };
    let first = replay();
    assert!(first.complete, "incomplete trace: {:?}", first.note);
    let runs = (20_000 / first.imported_ops.max(1)).clamp(1, 200);
    for _ in 0..21 {
        let start = Instant::now();
        for _ in 0..runs {
            replay();
        }
        samples.push(start.elapsed().as_nanos() / runs as u128);
    }
    samples.sort_unstable();
    println!(
        "steps={} frames={} runs_per_sample={} median_ns={} p95_ns={}",
        first.imported_ops,
        first.frames.len(),
        runs,
        samples[10],
        samples[19]
    );
    Ok(())
}
