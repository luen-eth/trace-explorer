//! CSV export helpers.
//!
//! Exports are built from the same JSON rows the JSON endpoints return, so a
//! CSV row and its JSON twin can never drift apart. Two properties are held
//! for every export:
//!
//! * **Byte stability** — the same query answered twice produces identical
//!   bytes. Rows keep the query's deterministic order, there is no timestamp
//!   or random element in the file, and amounts stay decimal strings that
//!   never pass through a float.
//! * **Honest typing** — uint256 amounts are plain decimal integers in base
//!   units, addresses are checksummed hex, hashes are lowercase `0x…`, and a
//!   value the backend did not report is an empty field, never a zero or a
//!   guess.
//!
//! Fields are escaped per RFC 4180 (quote when the field contains a comma, a
//! quote or a newline; double embedded quotes). Lines end with `\n`.

use serde_json::Value;

/// Escape one CSV field per RFC 4180.
pub fn field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Render one record; `fields` are already plain strings.
pub fn row(fields: &[String]) -> String {
    let mut out = String::new();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&field(f));
    }
    out.push('\n');
    out
}

/// A JSON value as CSV text: strings verbatim, numbers as integers, null and
/// missing as the empty field.
fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn pick(item: &Value, key: &str) -> String {
    text(item.get(key).unwrap_or(&Value::Null))
}

/// Token transfers export: one row per transfer, newest block first.
///
/// Columns: block_number, tx_hash, log_index, batch_index, kind, from, to,
/// amount (base units, decimal), token_id (decimal or empty), standard.
pub fn transfers_csv(items: &[Value]) -> String {
    let mut out = String::from(
        "block_number,tx_hash,log_index,batch_index,kind,from,to,amount,token_id,standard\n",
    );
    for item in items {
        out += &row(&[
            pick(item, "block_number"),
            pick(item, "tx_hash"),
            pick(item, "log_index"),
            pick(item, "batch_index"),
            pick(item, "kind"),
            pick(item, "from"),
            pick(item, "to"),
            pick(item, "amount"),
            pick(item, "token_id"),
            pick(item, "standard"),
        ]);
    }
    out
}

/// Token holders export: one row per holder, largest derived balance first.
///
/// Columns: address, balance (base units, decimal). Balances are derived from
/// indexed canonical transfers; the export says nothing beyond that.
pub fn holders_csv(items: &[Value]) -> String {
    let mut out = String::from("address,balance\n");
    for item in items {
        out += &row(&[pick(item, "address"), pick(item, "balance")]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn escaping_follows_rfc4180() {
        assert_eq!(field("plain"), "plain");
        assert_eq!(field("a,b"), "\"a,b\"");
        assert_eq!(field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(field("line\nbreak"), "\"line\nbreak\"");
        // A field that needs no escaping is not quoted.
        assert!(!field("0xabc").starts_with('"'));
    }

    #[test]
    fn the_same_rows_produce_the_same_bytes() {
        let items = vec![
            json!({"block_number": 10, "tx_hash": "0xabc", "log_index": 1,
                   "batch_index": 0, "kind": "transfer", "from": "0xA", "to": "0xB",
                   "amount": "1000000000000000000", "token_id": null, "standard": "erc20"}),
            json!({"block_number": 9, "tx_hash": "0:def", "log_index": 0,
                   "batch_index": 0, "kind": "transfer", "from": null, "to": "0xC",
                   "amount": "78000000000000000000", "token_id": "3", "standard": "erc721"}),
        ];
        let first = transfers_csv(&items);
        let second = transfers_csv(&items);
        assert_eq!(
            first, second,
            "two identical queries must export identical bytes"
        );
        // uint256 values survive as exact decimal strings, never floats.
        assert!(first.contains("1000000000000000000"));
        assert!(first.contains("78000000000000000000"));
        // A missing value is an empty field, not a zero.
        assert!(first.contains(",0,0,transfer,,0xC,"));
        assert_eq!(
            first.lines().next().unwrap(),
            "block_number,tx_hash,log_index,batch_index,kind,from,to,amount,token_id,standard"
        );
        assert_eq!(first.lines().count(), 3);
    }

    #[test]
    fn holders_export_is_two_columns_and_stable() {
        let items = vec![json!({"address": "0xA", "balance": "42"})];
        assert_eq!(holders_csv(&items), "address,balance\n0xA,42\n");
        assert_eq!(holders_csv(&items), holders_csv(&items));
    }
}
