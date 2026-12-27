// SPDX-License-Identifier: LicenseRef-Proprietary
//! One register snapshot (including a failed read) for this inbox request.
use console_compliance_adapter_postgres::statutory::StatutoryRegister;
use console_kernel_core::{KernelError, OrgId};
use sqlx::{Acquire, PgConnection};
use std::sync::Arc;
use time::{Date, OffsetDateTime};
use tokio::sync::OnceCell;

pub(super) type Register = Arc<OnceCell<Result<StatutoryRegister, KernelError>>>;

pub(super) async fn get_in(
    conn: &mut PgConnection,
    register: &Register,
    org: OrgId,
    as_of: OffsetDateTime,
) -> Result<StatutoryRegister, KernelError> {
    register
        .get_or_init(|| read(conn, org, as_of))
        .await
        .clone()
}

async fn read(
    conn: &mut PgConnection,
    org: OrgId,
    as_of: OffsetDateTime,
) -> Result<StatutoryRegister, KernelError> {
    let result = async {
        // A broken source must not take the other source's shared register down.
        let mut bounds = conn.begin().await.map_err(db)?;
        let dates = sqlx::query_scalar::<_, Vec<Option<Date>>>(
            "SELECT ARRAY[min(on_date),max(on_date)] FROM ( \
            SELECT effective_date::date AS on_date FROM employee_lifecycle_events WHERE org_id=$1 \
            UNION ALL SELECT anchor_on FROM insurance_filing_requests WHERE org_id=$1 \
            UNION ALL SELECT effective_exit_date FROM employee_exit_cases WHERE org_id=$1 \
            UNION ALL SELECT entity_try_iso_date(hire_date) FROM employees WHERE org_id=$1 \
            UNION ALL SELECT ($2::timestamptz AT TIME ZONE z.time_zone)::date FROM ( \
                SELECT time_zone FROM lifecycle_country_packs WHERE is_default \
                UNION SELECT time_zone FROM workplaces WHERE org_id=$1 \
                UNION SELECT time_zone FROM legal_entities WHERE org_id=$1) z) dates",
        )
        .bind(org.as_uuid())
        .bind(as_of)
        .fetch_one(bounds.as_mut())
        .await;
        let dates = match dates {
            Ok(dates) => {
                bounds.commit().await.map_err(db)?;
                dates.into_iter().flatten().collect::<Vec<_>>()
            }
            Err(_) => {
                bounds.rollback().await.map_err(db)?;
                Vec::new()
            }
        };
        console_platform_db::statutory_read::load_statutory_register_for_dates(conn, &dates).await
    }
    .await;
    result.map_err(|error: KernelError| {
        tracing::error!(source = "statutory_register", failure_kind = "register_fault", error = %error, "action-inbox register unavailable");
        error
    })
}

fn db(error: sqlx::Error) -> KernelError {
    let error = console_platform_db::DbError::from(error);
    KernelError::new(error.kind(), error.to_string())
}
