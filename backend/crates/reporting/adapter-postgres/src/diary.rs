// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

impl PgKpiRepository {
    pub(super) async fn get_or_generate_work_diary_inner(
        &self,
        query: WorkDiaryQuery,
    ) -> Result<WorkDiaryDraft, PgReportingError> {
        let org = current_org().map_err(KernelError::from)?;
        let org_uuid = *org.as_uuid();
        let scope_key = scope_key(query.audience.as_scope());
        if let Some(draft) = self.fetch_work_diary(query.date, &scope_key).await? {
            return Ok(draft);
        }

        let body = self.generate_work_diary_body(&query).await?;
        let body_value = serde_json::to_value(&body)?;
        let draft_id = uuid::Uuid::new_v4();
        let branch_id = single_branch(query.audience.as_scope());
        let event = audit_event(
            "work_diary.generate",
            query.actor,
            "work_diary_draft",
            draft_id,
            branch_id,
            query.trace,
            query.occurred_at,
        )?
        .with_org(org);

        let actor = *query.actor.as_uuid();
        let date = query.date;
        let status = WorkDiaryStatus::Draft.as_str();
        let scope_key_for_insert = scope_key.clone();
        let branch_uuid = branch_id.map(|id| *id.as_uuid());
        let occurred_at = query.occurred_at;
        let created = with_audit::<_, (), PgReportingError>(&self.pool, event, |tx| {
            Box::pin(async move {
                sqlx::query(
                    r#"
                    INSERT INTO work_diary_drafts (
                        id, diary_date, branch_id, scope_key, status, body,
                        generated_by, generated_at, created_at, updated_at, org_id
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $8, $9)
                    "#,
                )
                .bind(draft_id)
                .bind(date)
                .bind(branch_uuid)
                .bind(scope_key_for_insert)
                .bind(status)
                .bind(body_value)
                .bind(actor)
                .bind(occurred_at)
                .bind(org_uuid)
                .execute(tx.as_mut())
                .await?;
                Ok(())
            })
        })
        .await;
        match created {
            Ok(()) => {}
            // The failed insert and its audit event roll back together. Return
            // the winner's draft when two operators first open the same date.
            Err(PgReportingError::Sqlx(sqlx::Error::Database(e)))
                if e.constraint() == Some("work_diary_org_date_scope") => {}
            Err(other) => return Err(other),
        }
        self.fetch_work_diary(query.date, &scope_key)
            .await?
            .ok_or_else(|| {
                KernelError::not_found("generated work diary draft was not found after insert")
                    .into()
            })
    }

    pub(super) async fn update_work_diary_inner(
        &self,
        command: WorkDiaryUpdateCommand,
    ) -> Result<WorkDiaryDraft, PgReportingError> {
        let org = current_org().map_err(KernelError::from)?;
        let scope_key = scope_key(command.audience.as_scope());
        let existing = self
            .fetch_work_diary(command.date, &scope_key)
            .await?
            .ok_or_else(|| KernelError::not_found("work diary draft was not found"))?;
        if existing.status != WorkDiaryStatus::Draft {
            return Err(KernelError::conflict("confirmed work diary cannot be edited").into());
        }

        let body_value = serde_json::to_value(&command.body)?;
        let event = audit_event(
            "work_diary.update",
            command.actor,
            "work_diary_draft",
            existing.id,
            single_branch(command.audience.as_scope()),
            command.trace,
            command.occurred_at,
        )?
        .with_org(org);

        let actor = *command.actor.as_uuid();
        let date = command.date;
        let occurred_at = command.occurred_at;
        let scope_key_for_update = scope_key.clone();
        with_audit::<_, WorkDiaryDraft, PgReportingError>(&self.pool, event, |tx| {
            Box::pin(async move {
                let row = sqlx::query(
                    r#"
                    UPDATE work_diary_drafts
                    SET body = jsonb_set($3::jsonb, '{source_notes}', coalesce(body->'source_notes','[]'::jsonb)),
                        edited_by = $4,
                        edited_at = $5,
                        updated_at = greatest($5,updated_at+interval '1 microsecond')
                    WHERE diary_date = $1
                      AND scope_key = $2
                      AND status = 'DRAFT'
                      AND ($6::timestamptz IS NULL OR updated_at=$6)
                    RETURNING id, diary_date, status, body, confirmed_by, confirmed_at, updated_at
                    "#,
                )
                .bind(date)
                .bind(scope_key_for_update)
                .bind(body_value)
                .bind(actor)
                .bind(occurred_at)
                .bind(command.expected_updated_at)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| KernelError::conflict("work diary draft was not editable"))?;
                draft_from_row(&row)
            })
        })
        .await
    }

    pub(super) async fn confirm_work_diary_inner(
        &self,
        command: WorkDiaryConfirmCommand,
    ) -> Result<WorkDiaryDraft, PgReportingError> {
        let org = current_org().map_err(KernelError::from)?;
        let scope_key = scope_key(command.audience.as_scope());
        let existing = self
            .fetch_work_diary(command.date, &scope_key)
            .await?
            .ok_or_else(|| KernelError::not_found("work diary draft was not found"))?;
        if existing.status != WorkDiaryStatus::Draft {
            return Err(KernelError::conflict("work diary is already confirmed").into());
        }

        let event = audit_event(
            "work_diary.confirm",
            command.actor,
            "work_diary_draft",
            existing.id,
            single_branch(command.audience.as_scope()),
            command.trace,
            command.occurred_at,
        )?
        .with_org(org);

        let actor = *command.actor.as_uuid();
        let date = command.date;
        let occurred_at = command.occurred_at;
        let scope_key_for_update = scope_key.clone();
        with_audit::<_, WorkDiaryDraft, PgReportingError>(&self.pool, event, |tx| {
            Box::pin(async move {
                let row = sqlx::query(
                    r#"
                    UPDATE work_diary_drafts
                    SET status = 'CONFIRMED',
                        confirmed_by = $3,
                        confirmed_at = $4,
                        updated_at = greatest($4,updated_at+interval '1 microsecond')
                    WHERE diary_date = $1
                      AND scope_key = $2
                      AND status = 'DRAFT'
                      AND ($5::timestamptz IS NULL OR updated_at=$5)
                    RETURNING id, diary_date, status, body, confirmed_by, confirmed_at, updated_at
                    "#,
                )
                .bind(date)
                .bind(scope_key_for_update)
                .bind(actor)
                .bind(occurred_at)
                .bind(command.expected_updated_at)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| KernelError::conflict("work diary draft was not confirmable"))?;
                draft_from_row(&row)
            })
        })
        .await
    }

    pub(super) async fn fetch_work_diary(
        &self,
        date: Date,
        scope_key: &str,
    ) -> Result<Option<WorkDiaryDraft>, PgReportingError> {
        let scope_key = scope_key.to_owned();
        let org = current_org().map_err(KernelError::from)?;
        let row = with_org_conn::<_, _, PgReportingError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query(
                    r#"
            SELECT id, diary_date, status, body, confirmed_by, confirmed_at, updated_at
            FROM work_diary_drafts
            WHERE diary_date = $1
              AND scope_key = $2
            "#,
                )
                .bind(date)
                .bind(scope_key)
                .fetch_optional(tx.as_mut())
                .await?)
            })
        })
        .await?;

        row.map(|row| draft_from_row(&row)).transpose()
    }
}
