// SPDX-License-Identifier: LicenseRef-Proprietary
//! The planned rows as the preview shows them, beside the writes a commit takes.

use std::collections::BTreeMap;

use console_hr_domain::corrections::bulk::{FieldPath, RowOutcome};
use serde::Serialize;
use uuid::Uuid;

use super::super::{
    BulkCorrectionCounts, BulkCorrectionPreview, BulkCorrectionPreviewRow, SharedCorrectionField,
};
use super::{PlannedRow, PlannedWrites};
use crate::HrError;
use crate::digest::json_sha256_hex;

pub(in super::super) struct CorrectionPlan<'a> {
    pub preview: BulkCorrectionPreview,
    pub records: Vec<PlannedWrites<'a>>,
}

fn count(rows: &[BulkCorrectionPreviewRow]) -> BulkCorrectionCounts {
    let mut counts = BulkCorrectionCounts {
        selected: rows.len(),
        ..BulkCorrectionCounts::default()
    };
    for row in rows {
        match row.outcome {
            "CHANGE" => counts.change += 1,
            "PENDING" => counts.pending += 1,
            "UNCHANGED" => counts.unchanged += 1,
            _ => counts.refused += 1,
        }
    }
    counts
}

impl CorrectionPlan<'_> {
    /// Takes out every field that needs the sole holder's step-up, for a commit that carries
    /// none, and answers their names per row. A row with nothing else to write is refused.
    pub fn hold_for_step_up(&mut self) -> Vec<Vec<String>> {
        let held = (self.preview.rows.iter_mut().zip(&mut self.records))
            .map(|(row, record)| {
                let mut held = Vec::new();
                record.writes.retain(|((field, _), path)| {
                    let hold = *path == FieldPath::SoleHolderReview;
                    if hold {
                        held.push(field.clone());
                    }
                    !hold
                });
                if !held.is_empty() && record.writes.is_empty() {
                    row.outcome = RowOutcome::Refused.as_str();
                    row.code = Some("step_up_required");
                }
                held
            })
            .collect();
        self.preview.counts = count(&self.preview.rows);
        held
    }
}

/// Move the planned rows into the preview and retain the writes for commit.
pub(super) fn preview<'a>(
    planned: Vec<PlannedRow<'a>>,
    shared_fields: BTreeMap<String, SharedCorrectionField>,
    reason_code: &str,
    note: Option<&str>,
) -> Result<CorrectionPlan<'a>, HrError> {
    let (rows, records): (Vec<_>, Vec<_>) = planned.into_iter().map(|p| (p.row, p.record)).unzip();
    let counts = count(&rows);
    // Grid previews keep their existing digest when there are no shared fields.
    #[derive(Serialize)]
    struct CanonicalPreview<'a> {
        reason_code: &'a str,
        note: Option<&'a str>,
        #[serde(skip_serializing_if = "BTreeMap::is_empty")]
        shared_fields: &'a BTreeMap<String, SharedCorrectionField>,
        rows: &'a [BulkCorrectionPreviewRow],
    }
    let digest = json_sha256_hex(&CanonicalPreview {
        reason_code,
        note,
        shared_fields: &shared_fields,
        rows: &rows,
    })
    .map_err(|error| HrError::internal(format!("cannot serialize correction preview: {error}")))?;
    let preview_id = Uuid::parse_str(&digest[..32])
        .map_err(|_| HrError::internal("preview digest is not hex"))?;
    let step_up_required = records.iter().any(|p| {
        p.writes
            .iter()
            .any(|(_, path)| *path == FieldPath::SoleHolderReview)
    });
    Ok(CorrectionPlan {
        preview: BulkCorrectionPreview {
            preview_id,
            preview_digest: digest,
            counts,
            step_up_required,
            shared_fields,
            rows,
        },
        records,
    })
}
