// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who works a subject's review, and what each caller reads of it.
//!
//! Locks: a stage change takes its cycle row exclusively. Every other write
//! shares the cycle row and takes its own subject row, so reviewers in one
//! cycle write side by side and only writes on one subject queue. A write
//! locks the cycle before the subject, the order a stage change takes them in,
//! so the two cannot deadlock. Reads take neither lock, since an enrollment
//! never changes who reviews a subject.
use super::*;

pub(crate) struct Subject {
    pub(crate) cycle_stage: CycleStage,
    pub(crate) employee_id: Uuid,
    pub(crate) manager_user_id: UserId,
}

/// Lock a subject for a write: its cycle in share mode, then the subject.
pub(crate) async fn lock_subject(
    tx: &mut Transaction<'_, Postgres>,
    subject_id: Uuid,
) -> Result<Option<Subject>, PgEvaluationError> {
    let stage: Option<String> = sqlx::query_scalar(
        "SELECT stage FROM evaluation_cycles \
         WHERE id = (SELECT cycle_id FROM evaluation_subjects WHERE id = $1) FOR SHARE",
    )
    .bind(subject_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(stage) = stage else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT employee_id, manager_user_id FROM evaluation_subjects \
         WHERE id = $1 FOR NO KEY UPDATE",
    )
    .bind(subject_id)
    .fetch_optional(tx.as_mut())
    .await?;
    row.map(|row| subject(&stage, &row)).transpose()
}

pub(crate) async fn read_subject(
    tx: &mut Transaction<'_, Postgres>,
    subject_id: Uuid,
) -> Result<Option<Subject>, PgEvaluationError> {
    let row = sqlx::query(
        "SELECT c.stage, s.employee_id, s.manager_user_id \
         FROM evaluation_subjects s JOIN evaluation_cycles c ON c.id = s.cycle_id \
         WHERE s.id = $1",
    )
    .bind(subject_id)
    .fetch_optional(tx.as_mut())
    .await?;
    row.map(|row| subject(&row.try_get::<String, _>("stage")?, &row))
        .transpose()
}

fn subject(stage: &str, row: &PgRow) -> Result<Subject, PgEvaluationError> {
    Ok(Subject {
        cycle_stage: CycleStage::from_db(stage)?,
        employee_id: row.try_get("employee_id")?,
        manager_user_id: UserId::from_uuid(row.try_get("manager_user_id")?),
    })
}

/// Resolve the canonical `users.employee_id` relation in the same RLS-armed
/// transaction as the protected review write, and return it. A missing link is
/// never inferred from names, roles, or client-provided identity.
pub(crate) async fn require_review_relationship(
    tx: &mut Transaction<'_, Postgres>,
    actor: UserId,
    subject: &Subject,
    kind: ReviewKind,
) -> Result<Option<Uuid>, PgEvaluationError> {
    let actor_employee_id = lock_actor_employee_id(tx, actor).await?;
    if review_relationship_allows(
        actor,
        actor_employee_id,
        subject.employee_id,
        subject.manager_user_id,
        kind,
    ) {
        Ok(actor_employee_id)
    } else {
        // Keep relationship denials indistinguishable from an RLS-hidden
        // subject; a caller must not enumerate review assignments by probing
        // subject ids or review kinds.
        Err(KernelError::not_found("evaluation subject was not found").into())
    }
}

/// Hold the caller's account row in share mode, which conflicts with the
/// `UPDATE users SET employee_id = ...` that links or unlinks it: the review
/// decision and the work it guards see one link, without trusting a JWT claim.
/// Share mode conflicts with that update whether or not a unique index covers
/// the link, and lets concurrent reviews by one caller hold it together.
pub(crate) async fn lock_actor_employee_id(
    tx: &mut Transaction<'_, Postgres>,
    actor: UserId,
) -> Result<Option<Uuid>, PgEvaluationError> {
    sqlx::query_scalar("SELECT employee_id FROM users WHERE id = $1 FOR SHARE")
        .bind(*actor.as_uuid())
        .fetch_optional(tx.as_mut())
        .await
        .map(|employee_id: Option<Option<Uuid>>| employee_id.flatten())
        .map_err(Into::into)
}

fn review_relationship_allows(
    actor: UserId,
    actor_employee_id: Option<Uuid>,
    subject_employee_id: Uuid,
    manager_user_id: UserId,
    kind: ReviewKind,
) -> bool {
    match kind {
        ReviewKind::SelfReview => actor_employee_id == Some(subject_employee_id),
        ReviewKind::Manager => actor_employee_id.is_some() && manager_user_id == actor,
    }
}

/// The review kinds the enrollment gives this actor on this subject.
pub(crate) fn reviewer_kinds(
    actor: UserId,
    actor_employee_id: Option<Uuid>,
    subject_employee_id: Uuid,
    manager_user_id: UserId,
) -> Vec<ReviewKind> {
    [ReviewKind::SelfReview, ReviewKind::Manager]
        .into_iter()
        .filter(|kind| {
            review_relationship_allows(
                actor,
                actor_employee_id,
                subject_employee_id,
                manager_user_id,
                *kind,
            )
        })
        .collect()
}

/// What a reviewer reads of a subject: the goals and their own review. The
/// other reviewer's review, the calibration and the final grade stay with
/// cycle readers, since no step releases them to the reviewers yet.
pub(crate) fn reviewer_view(mut detail: SubjectDetail, kinds: &[ReviewKind]) -> SubjectDetail {
    detail.reviews.retain(|review| kinds.contains(&review.kind));
    detail.final_grade = None;
    detail.calibrated_grade = None;
    detail.calibration_reason = None;
    detail.calibrated_by = None;
    detail.calibrated_at = None;
    detail
}

/// What a cycle reader reads of a subject: all of it, except their own
/// subject, which they read only as its reviewer does. The HR record doors
/// likewise refuse one's own record.
pub(crate) async fn reader_view(
    tx: &mut Transaction<'_, Postgres>,
    actor: UserId,
    detail: SubjectDetail,
) -> Result<SubjectDetail, PgEvaluationError> {
    if !is_own_subject(tx, actor, detail.id).await? {
        return Ok(detail);
    }
    let employee = lock_actor_employee_id(tx, actor).await?;
    let manager = UserId::from_uuid(detail.manager_user_id);
    let kinds = reviewer_kinds(actor, employee, detail.employee_id, manager);
    Ok(reviewer_view(detail, &kinds))
}

/// Whether the subject is the caller's own evaluation: their linked employee,
/// or another record of the same person (the self rule the HR doors apply).
pub(crate) async fn is_own_subject(
    tx: &mut Transaction<'_, Postgres>,
    actor: UserId,
    subject_id: Uuid,
) -> Result<bool, PgEvaluationError> {
    let own: Option<bool> = sqlx::query_scalar(
        "SELECT COALESCE(u.employee_id = s.employee_id OR EXISTS ( \
           SELECT 1 FROM employee_person_bindings b \
           LEFT JOIN employee_person_bindings m ON m.org_id = b.org_id AND m.employee_id = u.employee_id \
           WHERE b.org_id = s.org_id AND b.employee_id = s.employee_id \
             AND (b.person_id = m.person_id OR b.person_id = u.employee_id)), false) \
         FROM evaluation_subjects s JOIN users u ON u.id = $1 \
         WHERE s.id = $2",
    )
    .bind(*actor.as_uuid())
    .bind(subject_id)
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(own.unwrap_or(false))
}

/// Whether an enrollment in a cycle that is not closed names `actor` as a
/// subject or as a linked manager: the navigation offers the review list only
/// then. Each side is one index probe (the few cycles not closed, by stage, then
/// the cycle-and-employee key; the manager index).
pub fn has_open_enrollment(
    pool: PgPool,
    org: OrgId,
    actor: UserId,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<bool, KernelError>> + Send>> {
    Box::pin(async move {
        with_org_conn(&pool, org, move |tx| {
            Box::pin(async move {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM users u \
                       JOIN evaluation_cycles c ON c.stage IN ('DRAFT', 'OPEN', 'CALIBRATION') \
                       JOIN evaluation_subjects s ON s.cycle_id = c.id AND s.employee_id = u.employee_id \
                       WHERE u.id = $1) \
                     OR EXISTS (SELECT 1 FROM users u \
                       JOIN evaluation_subjects s ON s.manager_user_id = u.id \
                       JOIN evaluation_cycles c ON c.id = s.cycle_id \
                         AND c.stage IN ('DRAFT', 'OPEN', 'CALIBRATION') \
                       WHERE u.id = $1 AND u.employee_id IS NOT NULL)",
                )
                .bind(*actor.as_uuid())
                .fetch_one(tx.as_mut())
                .await
                .map_err(DbError::from)
            })
        })
        .await
        .map_err(|_| KernelError::internal("evaluation enrollment could not be read"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_relationships_are_kind_aware_and_fail_closed_without_employee_link() {
        let subject_employee = Uuid::new_v4();
        let manager_employee = Uuid::new_v4();
        let subject_user = UserId::new();
        let manager_user = UserId::new();

        assert!(review_relationship_allows(
            subject_user,
            Some(subject_employee),
            subject_employee,
            manager_user,
            ReviewKind::SelfReview,
        ));
        assert!(!review_relationship_allows(
            subject_user,
            Some(subject_employee),
            subject_employee,
            manager_user,
            ReviewKind::Manager,
        ));
        assert!(review_relationship_allows(
            manager_user,
            Some(manager_employee),
            subject_employee,
            manager_user,
            ReviewKind::Manager,
        ));
        assert!(!review_relationship_allows(
            manager_user,
            Some(manager_employee),
            subject_employee,
            manager_user,
            ReviewKind::SelfReview,
        ));
        assert!(!review_relationship_allows(
            manager_user,
            None,
            subject_employee,
            manager_user,
            ReviewKind::Manager,
        ));
    }
}
