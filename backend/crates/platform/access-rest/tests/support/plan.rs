// SPDX-License-Identifier: LicenseRef-Proprietary
use serde_json::Value;

/// The tables a query plan reads in full, without the one reading allowed below.
pub fn full_scans(plan: &Value) -> Vec<&str> {
    let mut found = match plan {
        Value::Array(nodes) => nodes.iter().flat_map(full_scans).collect(),
        Value::Object(node) => node.values().flat_map(full_scans).collect(),
        _ => Vec::new(),
    };
    if plan["Node Type"] == "Seq Scan" && !asks_for_the_company(plan) {
        found.push(plan["Relation Name"].as_str().unwrap_or("unnamed"));
    }
    found
}

/// The policy on audit rows asks once per query whether the company still exists: one row by its key. The planner
/// reads the table for it instead of the index, because a table of a few rows is a single page.
fn asks_for_the_company(node: &Value) -> bool {
    node["Relation Name"] == "organizations"
        && node["Filter"]
            == "(id = (NULLIF(current_setting('app.current_org'::text, true), ''::text))::uuid)"
}
