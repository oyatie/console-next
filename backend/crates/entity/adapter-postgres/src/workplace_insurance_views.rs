// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace's four-social-insurance rows per insurer as of the read point.

use std::collections::HashMap;

use console_entity_application::{Formatted, InsuranceView, ReadPoint};
use console_entity_domain::codes::{InsuranceStatus, InsuranceUnitMode, Insurer};
use console_kernel_core::kr::InsuranceMgmtNo;
use sqlx::Row;
use uuid::Uuid;

use crate::{PgEntityError, Tx};

pub(crate) async fn insurance_views(
    tx: &mut Tx<'_>,
    workplaces: &[Uuid],
    point: ReadPoint,
) -> Result<HashMap<Uuid, Vec<InsuranceView>>, PgEntityError> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (workplace_id, insurer) workplace_id, insurer, version, effective_from, status, mgmt_no, \
                established_on, unit_mode, main_workplace_id, effective_from > $2 AS before_first \
         FROM workplace_insurance_revisions WHERE workplace_id = ANY($1) \
           AND ($3::timestamptz IS NULL OR created_at <= $3) \
         ORDER BY workplace_id, insurer, effective_from > $2, abs(effective_from - $2), version DESC",
    )
    .bind(workplaces)
    .bind(point.as_of)
    .bind(point.known_at)
    .fetch_all(tx.as_mut())
    .await?;
    let mut out: HashMap<Uuid, Vec<InsuranceView>> = HashMap::new();
    for r in &rows {
        let insurer: String = r.try_get("insurer")?;
        let status: String = r.try_get("status")?;
        let unit: String = r.try_get("unit_mode")?;
        let (Some(insurer), Some(status), Some(unit_mode)) = (
            Insurer::parse(&insurer),
            InsuranceStatus::parse(&status),
            InsuranceUnitMode::parse(&unit),
        ) else {
            continue;
        };
        let mgmt: Option<String> = r.try_get("mgmt_no")?;
        out.entry(r.try_get("workplace_id")?)
            .or_default()
            .push(InsuranceView {
                insurer,
                version: r.try_get("version")?,
                effective_from: r.try_get("effective_from")?,
                before_first_record: r.try_get("before_first")?,
                status,
                mgmt_no: mgmt
                    .and_then(|m| InsuranceMgmtNo::parse(&m).ok())
                    .map(|m| Formatted {
                        value: m.as_str().into(),
                        display: m.display(),
                    }),
                established_on: r.try_get("established_on")?,
                unit_mode,
                main_workplace_id: r.try_get("main_workplace_id")?,
            });
    }
    Ok(out)
}
