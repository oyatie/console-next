// SPDX-License-Identifier: LicenseRef-Proprietary
use serde_json::Value;

/// The tables a query plan reads in full. `organizations` is left out: the policy on audit rows asks it once per
/// query whether the company still exists, and its few rows are read faster than an index.
pub fn full_scans(plan: &Value) -> Vec<&str> {
    let mut found = match plan {
        Value::Array(nodes) => nodes.iter().flat_map(full_scans).collect(),
        Value::Object(node) => node.values().flat_map(full_scans).collect(),
        _ => Vec::new(),
    };
    if plan["Node Type"] == "Seq Scan" && plan["Relation Name"] != "organizations" {
        found.push(plan["Relation Name"].as_str().unwrap_or("a subquery"));
    }
    found
}
