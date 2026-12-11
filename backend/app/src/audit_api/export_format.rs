// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cursor encoding, sensitive-field masking, digesting, and JSONL/CSV formatting for SIEM audit exports.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::http::error::ApiError;
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::AuditRecord;

pub(crate) const MAX_LOGGED_EXPORT_SUBJECTS: usize = 100;
const REDACTED: &str = "[REDACTED]";

const SENSITIVE_KEY_TOKENS: &[&str] = &[
    "rrn",
    "resident",
    "national_id",
    "passport",
    "alien_reg",
    "ssn",
    "bank_account",
    "account_number",
    "iban",
    "card_number",
    "password",
    "passwd",
    "secret",
    "token",
    "private_key",
    "api_key",
    "credential",
    "salary",
    "base_pay",
    "net_pay",
    "gross_pay",
    "phone",
    "mobile",
    "email",
    "address",
    "birth_date",
    "date_of_birth",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuditExportFormat {
    Jsonl,
    Csv,
}

impl AuditExportFormat {
    pub(crate) fn parse(raw: Option<&str>) -> Result<Self, ApiError> {
        match raw.map(str::trim).filter(|v| !v.is_empty()) {
            None | Some("jsonl") => Ok(Self::Jsonl),
            Some("csv") => Ok(Self::Csv),
            Some(_) => Err(ApiError::validation("format must be 'jsonl' or 'csv'")),
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Jsonl => "jsonl",
            Self::Csv => "csv",
        }
    }

    pub(crate) const fn content_type(self) -> &'static str {
        match self {
            Self::Jsonl => "application/x-ndjson; charset=utf-8",
            Self::Csv => "text/csv; charset=utf-8",
        }
    }

    pub(crate) const fn content_disposition(self) -> &'static str {
        match self {
            Self::Jsonl => "attachment; filename=\"audit-export.jsonl\"",
            Self::Csv => "attachment; filename=\"audit-export.csv\"",
        }
    }
}

pub(crate) fn encode_cursor(occurred_at: OffsetDateTime, id: Uuid) -> String {
    format!("{}:{id}", occurred_at.unix_timestamp_nanos())
}

pub(crate) fn decode_cursor(raw: &str) -> Result<(OffsetDateTime, Uuid), ApiError> {
    let (nanos_str, id_str) = raw
        .trim()
        .split_once(':')
        .ok_or_else(|| ApiError::validation("cursor must be '<unix_nanos>:<uuid>'"))?;
    let nanos: i128 = nanos_str
        .parse()
        .map_err(|_| ApiError::validation("cursor timestamp is invalid"))?;
    let occurred_at = OffsetDateTime::from_unix_timestamp_nanos(nanos)
        .map_err(|_| ApiError::validation("cursor timestamp is out of range"))?;
    let id = Uuid::parse_str(id_str).map_err(|_| ApiError::validation("cursor id is invalid"))?;
    Ok((occurred_at, id))
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SENSITIVE_KEY_TOKENS
        .iter()
        .any(|token| lower.contains(token))
}

fn mask_json_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if is_sensitive_key(key) {
                    if !entry.is_null() {
                        *entry = Value::String(REDACTED.to_owned());
                    }
                } else {
                    mask_json_value(entry);
                }
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                mask_json_value(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Mask sensitive PII/credential/pay fields in audit payloads before export.
pub(crate) fn mask_record_for_export(record: &mut AuditRecord) {
    if record.context.ip.is_some() {
        record.context.ip = Some(REDACTED.to_owned());
    }
    if record.context.session_id.is_some() {
        record.context.session_id = None;
    }
    if let Some(snap) = record.before_snap.as_mut() {
        mask_json_value(snap);
    }
    if let Some(snap) = record.after_snap.as_mut() {
        mask_json_value(snap);
    }
    if let Some(snap) = record.context.decision_snapshot.as_mut() {
        mask_json_value(snap);
    }
}

/// Summarize distinct exported target subjects (`target_type:target_id`) with bounded list.
pub(crate) fn summarize_export_subjects(rows: &[AuditRecord]) -> (usize, Vec<String>, bool) {
    let mut distinct = BTreeSet::new();
    for row in rows {
        distinct.insert(format!("{}:{}", row.target_type, row.target_id));
    }
    let total = distinct.len();
    let subjects: Vec<String> = distinct
        .into_iter()
        .take(MAX_LOGGED_EXPORT_SUBJECTS)
        .collect();
    (total, subjects, total > MAX_LOGGED_EXPORT_SUBJECTS)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub(crate) fn csv_cell(raw: &str) -> String {
    let trimmed = raw.trim_start();
    let neutralized = if raw.starts_with(['=', '+', '-', '@', '\t', '\r'])
        || trimmed.starts_with(['=', '+', '-', '@'])
    {
        format!("'{raw}")
    } else {
        raw.to_owned()
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized
    }
}

pub(crate) fn render_export(
    format: AuditExportFormat,
    rows: &[AuditRecord],
) -> Result<String, ApiError> {
    match format {
        AuditExportFormat::Jsonl => {
            let mut out = String::new();
            for row in rows {
                let line = serde_json::to_string(row)
                    .map_err(|_| ApiError::internal("failed to serialize audit record"))?;
                out.push_str(&line);
                out.push('\n');
            }
            Ok(out)
        }
        AuditExportFormat::Csv => {
            let mut out = String::from(
                "id,occurred_at,actor,actor_display,action,target_type,target_id,branch_id,outcome,source,change_mode,reason_code,trace_id,span_id,anomaly\n",
            );
            for row in rows {
                let occurred = row
                    .occurred_at
                    .format(&Rfc3339)
                    .unwrap_or_else(|_| row.occurred_at.unix_timestamp().to_string());
                let actor = row.actor.map(|id| id.to_string()).unwrap_or_default();
                let branch = row.branch_id.map(|id| id.to_string()).unwrap_or_default();
                let anomaly = row
                    .context
                    .anomaly
                    .map(|flag| flag.to_string())
                    .unwrap_or_default();
                let cols = [
                    row.id.to_string(),
                    occurred,
                    actor,
                    row.context.actor_display.clone().unwrap_or_default(),
                    row.action.clone(),
                    row.target_type.clone(),
                    row.target_id.clone(),
                    branch,
                    row.context.outcome.clone().unwrap_or_default(),
                    row.context.source.clone().unwrap_or_default(),
                    row.context.change_mode.clone().unwrap_or_default(),
                    row.context.reason_code.clone().unwrap_or_default(),
                    row.context.trace_id.clone(),
                    row.context.span_id.clone(),
                    anomaly,
                ];
                for (index, col) in cols.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&csv_cell(col));
                }
                out.push('\n');
            }
            Ok(out)
        }
    }
}
