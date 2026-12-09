// SPDX-License-Identifier: LicenseRef-Proprietary
use time::macros::datetime;
use uuid::Uuid;

use super::super::context::AuditRecordContext;
use super::super::export_format::{
    AuditExportFormat, csv_cell, decode_cursor, encode_cursor, render_export,
};
use super::AuditRecord;

fn sample_record(action: &str, target_id: &str) -> AuditRecord {
    AuditRecord {
        id: Uuid::from_u128(1),
        actor: Some(Uuid::from_u128(2)),
        action: action.into(),
        target_type: "org_unit".into(),
        target_id: target_id.into(),
        branch_id: None,
        before_snap: None,
        after_snap: None,
        context: AuditRecordContext {
            ip: None,
            user_agent: None,
            auth_method: None,
            device: None,
            classification_badges: None,
            anomaly: Some(false),
            reason: None,
            trace_id: "0123456789abcdef0123456789abcdef".into(),
            span_id: "0123456789abcdef".into(),
            source: Some("CONSOLE".into()),
            change_mode: Some("GOVERNED".into()),
            reason_code: None,
            decision_snapshot: None,
            command_id: None,
            scope_ids: None,
            actor_kind: None,
            principal_type: None,
            session_id: None,
            outcome: Some("ALLOWED".into()),
            actor_display: Some("=CMD|'/C calc'!A0".into()),
            actor_employer: None,
            row_hash_version: 1,
        },
        occurred_at: datetime!(2026-12-09 08:30:00.123456 UTC),
    }
}

#[test]
fn cursor_round_trips_and_rejects_malformed_values() {
    let ts = datetime!(2026-12-09 08:30:00.123456 UTC);
    let id = Uuid::new_v4();
    let encoded = encode_cursor(ts, id);
    assert_eq!(decode_cursor(&encoded).unwrap(), (ts, id));
    assert!(decode_cursor("not-a-cursor").is_err());
    assert!(decode_cursor("abc:00000000-0000-0000-0000-000000000001").is_err());
    assert!(decode_cursor("123:not-a-uuid").is_err());
}

#[test]
fn format_parser_defaults_to_jsonl_and_rejects_unknown_formats() {
    assert_eq!(
        AuditExportFormat::parse(None).unwrap(),
        AuditExportFormat::Jsonl
    );
    assert_eq!(
        AuditExportFormat::parse(Some("csv")).unwrap(),
        AuditExportFormat::Csv
    );
    assert!(AuditExportFormat::parse(Some("xml")).is_err());
}

#[test]
fn csv_export_neutralizes_formula_injection_and_preserves_quotes() {
    assert_eq!(csv_cell("=SUM(A1:A2)"), "'=SUM(A1:A2)");
    assert_eq!(csv_cell("+1+1"), "'+1+1");
    assert_eq!(csv_cell("a,b\"c"), "\"a,b\"\"c\"");
    let rendered = render_export(
        AuditExportFormat::Csv,
        &[sample_record("org_unit.reactivate", "unit-1,quoted")],
    )
    .unwrap();
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("id,occurred_at,actor,actor_display,action,"));
    assert!(lines[1].contains("'=CMD|'/C calc'!A0"));
    assert!(lines[1].contains("\"unit-1,quoted\""));
}

#[test]
fn jsonl_export_emits_one_valid_json_line_per_record() {
    let rendered = render_export(
        AuditExportFormat::Jsonl,
        &[sample_record("audit.export", "jsonl")],
    )
    .unwrap();
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(lines.len(), 1);
    let parsed: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(parsed["action"], "audit.export");
    assert_eq!(parsed["target_id"], "jsonl");
}
