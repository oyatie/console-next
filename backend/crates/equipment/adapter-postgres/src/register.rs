// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::BranchScope;
fn branch_ids(scope: BranchScope) -> Option<Vec<Uuid>> {
    match scope {
        BranchScope::All => None,
        BranchScope::Branches(ids) => Some(ids.into_iter().map(|b| *b.as_uuid()).collect()),
    }
}

impl PgEquipment3rStore {
    pub async fn list_units(
        &self,
        offset: i64,
        limit: i64,
        search: String,
        scope: BranchScope,
    ) -> Result<Value, PgEquipment3rError> {
        let org = current_org().map_err(KernelError::from)?;
        let rows = with_org_conn::<_, _, PgEquipment3rError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                sqlx::query(
                    "SELECT id,serial_no,model_name,capacity_class,availability,acquisition_cost_minor,branch_id FROM equipment_3r_units WHERE ($4::uuid[] IS NULL OR branch_id = ANY($4)) AND strpos(lower(serial_no || ' ' || model_name), lower($3)) > 0 ORDER BY created_at DESC, id LIMIT $1 OFFSET $2",
                )
                .bind(limit)
                .bind(offset)
                .bind(search)
                .bind(branch_ids(scope))
                .fetch_all(tx.as_mut())
                .await
                .map_err(Into::into)
            })
        })
        .await?;
        let units = rows
            .iter()
            .map(unit_view_row)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Value::Array(units))
    }

    pub async fn list_cases(
        &self,
        offset: i64,
        limit: i64,
        search: String,
        scope: BranchScope,
    ) -> Result<Value, PgEquipment3rError> {
        let org = current_org().map_err(KernelError::from)?;
        let rows = with_org_conn::<_, _, PgEquipment3rError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                sqlx::query(
                    "SELECT id,unit_id,status,customer_name,site_reference,monthly_rate_minor,duration_months,currency_code,branch_id FROM equipment_3r_rental_cases WHERE ($4::uuid[] IS NULL OR branch_id = ANY($4)) AND strpos(lower(customer_name || ' ' || site_reference), lower($3)) > 0 ORDER BY created_at DESC, id LIMIT $1 OFFSET $2",
                )
                .bind(limit)
                .bind(offset)
                .bind(search)
                .bind(branch_ids(scope))
                .fetch_all(tx.as_mut())
                .await
                .map_err(Into::into)
            })
        })
        .await?;
        let cases = rows
            .iter()
            .map(|row| case_view_map(row).map(Value::Object))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Value::Array(cases))
    }

    pub async fn unit_history(
        &self,
        unit: Uuid,
        offset: i64,
        limit: i64,
    ) -> Result<(Value, BranchId), PgEquipment3rError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn::<_, _, PgEquipment3rError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let branch: Uuid =
                    sqlx::query_scalar("SELECT branch_id FROM equipment_3r_units WHERE id=$1")
                        .bind(unit)
                        .fetch_optional(tx.as_mut())
                        .await?
                        .ok_or_else(|| KernelError::not_found("equipment unit was not found"))?;
                let rows = sqlx::query(
                    "SELECT aggregate_kind,aggregate_id,transition,actor_id,occurred_at FROM equipment_3r_history \
                     WHERE aggregate_id=$1 \
                        OR aggregate_id IN (SELECT id FROM equipment_3r_rental_cases WHERE unit_id=$1) \
                        OR aggregate_id IN (SELECT id FROM equipment_3r_dispositions WHERE unit_id=$1) \
                     ORDER BY occurred_at DESC, id LIMIT $2 OFFSET $3",
                )
                .bind(unit)
                .bind(limit)
                .bind(offset)
                .fetch_all(tx.as_mut())
                .await?;
                let mut entries = Vec::with_capacity(rows.len());
                for row in &rows {
                    entries.push(json!({
                        "aggregateKind": row.try_get::<String, _>("aggregate_kind")?,
                        "aggregateId": row.try_get::<Uuid, _>("aggregate_id")?,
                        "transition": row.try_get::<String, _>("transition")?,
                        "actorId": row.try_get::<Uuid, _>("actor_id")?,
                        "occurredAt": rfc3339(row.try_get("occurred_at")?)?,
                    }));
                }
                Ok((Value::Array(entries), BranchId::from_uuid(branch)))
            })
        })
        .await
    }
}
