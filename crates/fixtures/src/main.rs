mod abi;
mod env;
mod erc4337;
mod scenarios;

use std::path::Path;

use anyhow::{bail, Context, Result};
use env::Node;
use serde_json::{json, Value};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("scenario");
    let mut manifest_path: Option<String> = None;
    let mut mode = "full";
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => {
                manifest_path = args.get(i + 1).cloned();
                i += 2;
            }
            "--mode" => {
                mode = args.get(i + 1).map(String::as_str).unwrap_or("full");
                i += 2;
            }
            other => bail!("unknown argument {other}; usage: <deploy|scenario|stress|trace-check|snapshot> [--manifest PATH] [--mode full|light]"),
        }
    }

    let node = Node::connect_from_env().await?;
    let chain_id = node.chain_id().await?;
    let accounts = node.accounts().await?;
    if accounts.len() < 5 {
        bail!("the node must expose at least 5 unlocked accounts");
    }
    let head = node.block_number().await?;
    tracing::info!(chain_id, head, accounts = accounts.len(), "fixture node ready");

    let mut manifest = json!({
        "chain_id": chain_id,
        "network": node.network_id().await.unwrap_or_else(|_| "unknown".into()),
        "rpc": node.url(),
        "head_at_start": head,
        "accounts": accounts.iter().map(|a| abi::addr_json(*a)).collect::<Vec<_>>(),
        "contracts": {},
        "scenarios": {},
        "skipped": [],
    });

    match command {
        "snapshot" => {
            let id = node.snapshot().await?;
            println!("{}", json!({"snapshot": id}));
            return Ok(());
        }
        "trace-check" => {
            let tx = args.get(1).cloned().unwrap_or_default();
            if tx.is_empty() {
                bail!("trace-check needs a transaction hash");
            }
            let out = scenarios::trace_check(&node, &tx).await?;
            println!("{}", serde_json::to_string_pretty(&out)?);
            return Ok(());
        }
        "deploy" => {
            // Deploy only, without scenarios (used by the smoke test).
            let out = scenarios::deploy_only(&node, &accounts).await?;
            merge(&mut manifest, out);
        }
        "scenario" => {
            let out = scenarios::run_all(&node, &accounts, mode).await?;
            merge(&mut manifest, out);
        }
        "stress" => {
            let out = scenarios::stress(&node, &accounts).await?;
            merge(&mut manifest, out);
        }
        other => bail!("unknown command {other}"),
    }

    let text = serde_json::to_string_pretty(&manifest)?;
    match manifest_path {
        Some(path) => {
            if let Some(parent) = Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&path, &text).with_context(|| format!("writing {path}"))?;
            tracing::info!(path, "manifest written");
        }
        None => println!("{text}"),
    }
    Ok(())
}

fn merge(into: &mut Value, from: Value) {
    if let (Some(a), Some(b)) = (into.as_object_mut(), from.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
}
