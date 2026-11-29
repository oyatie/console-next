// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_evaluation_application::EnrollmentCandidate;

impl PgEvaluationStore {
    pub async fn enrollment_candidates(
        &self,
        search: String,
        managers: bool,
        offset: i64,
    ) -> Result<Vec<EnrollmentCandidate>, PgEvaluationError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move {
                let rows = sqlx::query(
                    "SELECT CASE WHEN $2 THEN u.id ELSE e.id END AS id,
                            e.name, e.employee_number, e.org_unit
                       FROM person_employees_current e
                       LEFT JOIN users u ON $2 AND u.employee_id = e.id AND u.org_id = e.org_id AND u.is_active
                      WHERE (NOT $2 OR u.id IS NOT NULL)
                        AND (strpos(lower(e.name), lower($1)) > 0
                             OR strpos(lower(e.employee_number), lower($1)) > 0)
                      ORDER BY e.name, e.employee_number NULLS LAST, e.id, u.id LIMIT 31 OFFSET $3",
                )
                .bind(search)
                .bind(managers)
                .bind(offset)
                .fetch_all(tx.as_mut())
                .await?;
                rows.iter().map(|r| Ok(EnrollmentCandidate {
                    id: r.try_get("id")?,
                    name: r.try_get("name")?,
                    employee_number: r.try_get("employee_number")?,
                    org_unit: r.try_get("org_unit")?,
                })).collect()
            })
        }).await
    }
    pub async fn add_subject(
        &self,
        actor: UserId,
        cycle_id: Uuid,
        employee_id: Uuid,
        manager_user_id: UserId,
    ) -> Result<SubjectDetail, PgEvaluationError> {
        let org = current_org().map_err(KernelError::from)?;
        let now = OffsetDateTime::now_utc();
        let id = Uuid::new_v4();
        with_audits(&self.pool, org, move |tx| {
            Box::pin(async move {
                let stage = cycle_stage(tx, cycle_id, true)
                    .await?
                    .ok_or_else(|| KernelError::not_found("evaluation cycle was not found"))?;
                if !matches!(stage, CycleStage::Draft | CycleStage::Open) {
                    return Err(KernelError::conflict(
                        "subjects can be enrolled only while the cycle is draft or open",
                    )
                    .into());
                }
                let employee: Option<i32> =
                    sqlx::query_scalar("SELECT 1 FROM employees WHERE id = $1")
                        .bind(employee_id)
                        .fetch_optional(tx.as_mut())
                        .await?;
                if employee.is_none() {
                    return Err(KernelError::not_found("employee was not found").into());
                }
                let manager: Option<i32> =
                    sqlx::query_scalar("SELECT 1 FROM users WHERE id = $1 AND is_active AND employee_id IS NOT NULL FOR SHARE")
                        .bind(*manager_user_id.as_uuid())
                        .fetch_optional(tx.as_mut())
                        .await?;
                if manager.is_none() {
                    return Err(KernelError::not_found("manager user was not found").into());
                }
                let duplicate: Option<i32> = sqlx::query_scalar(
                    "SELECT 1 FROM evaluation_subjects WHERE cycle_id = $1 AND employee_id = $2",
                )
                .bind(cycle_id)
                .bind(employee_id)
                .fetch_optional(tx.as_mut())
                .await?;
                if duplicate.is_some() {
                    return Err(KernelError::conflict(
                        "employee is already enrolled in this cycle",
                    )
                    .into());
                }
                sqlx::query(
                    "INSERT INTO evaluation_subjects \
                       (id, org_id, cycle_id, employee_id, manager_user_id, created_at, updated_at) \
                     VALUES ($1, $2, $3, $4, $5, $6, $6)",
                )
                .bind(id)
                .bind(*org.as_uuid())
                .bind(cycle_id)
                .bind(employee_id)
                .bind(*manager_user_id.as_uuid())
                .bind(now)
                .execute(tx.as_mut())
                .await?;
                let detail = load_subject_detail(tx, id)
                    .await?
                    .ok_or_else(|| KernelError::internal("enrolled subject did not load"))?;
                let event = audit_event(
                    org,
                    actor,
                    "evaluation.subject.added",
                    "evaluation_subject",
                    id,
                    now,
                    None,
                    Some(json!({
                        "cycle_id": cycle_id,
                        "employee_id": employee_id,
                        "manager_user_id": manager_user_id,
                    })),
                )?;
                Ok((detail, vec![event]))
            })
        })
        .await
    }
}
