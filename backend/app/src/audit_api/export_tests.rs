// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::BTreeSet;

use console_kernel_core::{BranchId, BranchScope, OrgId, TenantPhase, UserId};
use console_platform_authz::access::{
    AccessSlice, AccessSubject, Domain, HeldGrant, Level, NodeKind, RoleLine, scope_path,
};
use console_platform_authz::{Principal, Role, SupportPrincipal};
use serde_json::json;
use time::macros::datetime;
use uuid::Uuid;

use super::super::context::AuditRecordContext;
use super::super::export_format::{
    AuditExportFormat, csv_cell, decode_cursor, encode_cursor, mask_record_for_export,
    render_export, sha256_hex, summarize_export_subjects,
};
use super::super::export_query::{
    AuditExportQuery, ExportAuditSummary, audit_export_event, authorize_audit_export_with_access,
    normalize_export_query,
};
use super::{AuditRecord, AuditRowScope};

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

fn subject_with_audit_levels(
    org: OrgId,
    account: Uuid,
    is_ops: bool,
    levels: &[Level],
) -> AccessSubject {
    let grants = if levels.is_empty() {
        Vec::new()
    } else {
        vec![HeldGrant {
            grant_id: Uuid::new_v4(),
            role_id: Uuid::new_v4(),
            role_version: 1,
            scope: scope_path(org, NodeKind::Tenant, None, None),
            branches: BranchScope::All,
            lines: vec![RoleLine {
                domain: Domain::Audit,
                levels: levels.to_vec(),
            }],
        }]
    };
    AccessSubject {
        org,
        account,
        phase: TenantPhase::Operating,
        is_ops,
        grants,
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

#[test]
fn export_requires_audit_export_level_and_denies_view_only_and_support() {
    let org = OrgId::new();
    let user = UserId::new();
    let principal = Principal::new(user, org, BTreeSet::from([Role::Admin]), BranchScope::All);

    let view_only = subject_with_audit_levels(org, *user.as_uuid(), false, &[Level::View]);
    let view_slice = AccessSlice::compile(&view_only).unwrap();
    assert!(
        authorize_audit_export_with_access(&principal, &view_only, &view_slice).is_err(),
        "Audit View alone must not authorize audit export"
    );

    let export_holder = subject_with_audit_levels(org, *user.as_uuid(), false, &[Level::Export]);
    let export_slice = AccessSlice::compile(&export_holder).unwrap();
    assert!(matches!(
        authorize_audit_export_with_access(&principal, &export_holder, &export_slice),
        Ok(AuditRowScope::All)
    ));

    // Dedicated tenant-wide audit:export holder without branch memberships still exports tenant-wide.
    let audit_only_principal = Principal::new(
        user,
        org,
        BTreeSet::from([Role::Member]),
        BranchScope::Branches(BTreeSet::new()),
    );
    assert!(matches!(
        authorize_audit_export_with_access(&audit_only_principal, &export_holder, &export_slice),
        Ok(AuditRowScope::All)
    ));

    let ops = subject_with_audit_levels(org, *user.as_uuid(), true, &[]);
    let ops_slice = AccessSlice::compile(&ops).unwrap();
    assert!(matches!(
        authorize_audit_export_with_access(&principal, &ops, &ops_slice),
        Ok(AuditRowScope::All)
    ));

    let mut support = principal.clone();
    support.support = Some(
        serde_json::from_value::<SupportPrincipal>(json!({
            "active": true,
            "org_id": *org.as_uuid(),
            "operator_approved": true,
            "tenant_approved": true,
            "session_id": Uuid::new_v4(),
            "operator_label": "operator",
            "scope": ["audit"],
            "reveal_classes": [],
        }))
        .unwrap(),
    );
    assert!(
        authorize_audit_export_with_access(&support, &ops, &ops_slice).is_err(),
        "support session must never export audit logs"
    );

    // Narrow workplace-scoped audit:export (even paired with tenant-wide hr_basic:view)
    // must be refused with scope_tenant_wide_only.
    let le_id = Uuid::new_v4();
    let wp_id = Uuid::new_v4();
    let narrow_subject = AccessSubject {
        org,
        account: *user.as_uuid(),
        phase: TenantPhase::Operating,
        is_ops: false,
        grants: vec![
            HeldGrant {
                grant_id: Uuid::new_v4(),
                role_id: Uuid::new_v4(),
                role_version: 1,
                scope: scope_path(org, NodeKind::Workplace, Some(wp_id), Some(le_id)),
                branches: BranchScope::single(BranchId::new()),
                lines: vec![RoleLine {
                    domain: Domain::Audit,
                    levels: vec![Level::Export],
                }],
            },
            HeldGrant {
                grant_id: Uuid::new_v4(),
                role_id: Uuid::new_v4(),
                role_version: 1,
                scope: scope_path(org, NodeKind::Tenant, None, None),
                branches: BranchScope::All,
                lines: vec![RoleLine {
                    domain: Domain::HrBasic,
                    levels: vec![Level::View],
                }],
            },
        ],
    };
    let narrow_slice = AccessSlice::compile(&narrow_subject).unwrap();
    let err =
        authorize_audit_export_with_access(&principal, &narrow_subject, &narrow_slice).unwrap_err();
    assert_eq!(err.code(), "scope_tenant_wide_only");
}

#[test]
fn masking_redacts_sensitive_fields_and_audit_event_records_subjects_count_and_hash() {
    let mut row = sample_record("employee.update", "emp-42");
    let session_uuid = Uuid::from_u128(0xDEAD_BEEF_0001);
    row.context.ip = Some("198.51.100.10".into());
    row.context.session_id = Some(session_uuid);
    row.before_snap = Some(json!({
        "status": "ACTIVE",
        "rrn": "900101-1234567",
        "bank_account_number": "110-123-456789",
        "contact": { "email": "kim@example.com", "mobile_phone": "010-1234-5678" }
    }));
    row.after_snap = Some(json!({
        "status": "ACTIVE",
        "base_pay_krw": 5_000_000,
        "nested": [{ "api_key": "sk-live-secret", "department": "Ops" }]
    }));

    let mut dup = sample_record("employee.update", "emp-42");
    dup.id = Uuid::from_u128(2);
    let mut other = sample_record("org_unit.reactivate", "unit-7");
    other.id = Uuid::from_u128(3);
    let mut rows = vec![row, dup, other];
    let (subjects_count, subjects, truncated) = summarize_export_subjects(&rows);
    assert_eq!(subjects_count, 2);
    assert!(!truncated);
    assert_eq!(subjects, vec!["org_unit:emp-42", "org_unit:unit-7"]);

    for item in &mut rows {
        mask_record_for_export(item);
    }
    let rendered = render_export(AuditExportFormat::Jsonl, &rows).unwrap();
    assert!(!rendered.contains("900101-1234567"));
    assert!(!rendered.contains("110-123-456789"));
    assert!(!rendered.contains("kim@example.com"));
    assert!(!rendered.contains("010-1234-5678"));
    assert!(!rendered.contains("5000000"));
    assert!(!rendered.contains("sk-live-secret"));
    assert!(!rendered.contains("198.51.100.10"));
    assert!(!rendered.contains(&session_uuid.to_string()));
    assert!(rendered.contains("[REDACTED]"));
    assert!(rendered.contains("Ops"));

    let digest = sha256_hex(rendered.as_bytes());
    assert_eq!(digest.len(), 64);

    let principal = Principal::new(
        UserId::new(),
        OrgId::new(),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::single(BranchId::new()),
    );
    let query = normalize_export_query(AuditExportQuery {
        format: Some("jsonl".into()),
        limit: Some(50),
        cursor: None,
        target_type: None,
        target_id: None,
        actor: None,
        trace_id: None,
        from: None,
        to: None,
    })
    .unwrap();
    let event = audit_export_event(
        &principal,
        None,
        &query,
        &ExportAuditSummary {
            row_count: rows.len(),
            subjects_count,
            subjects,
            subjects_truncated: truncated,
            content_sha256: digest.clone(),
            has_more: false,
        },
    )
    .unwrap();
    let snap = event.after.unwrap();
    assert_eq!(snap["row_count"], 3);
    assert_eq!(snap["subjects_count"], 2);
    assert_eq!(snap["content_sha256"], digest);
    assert_eq!(snap["subjects"].as_array().unwrap().len(), 2);
}
