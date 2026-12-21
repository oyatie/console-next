use crate::*;

impl PgOrgChangeStore {
    pub async fn list(&self, filter: ListFilter) -> Result<OrgChangePage, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        let limit = filter.limit.unwrap_or(50).clamp(1, 200);
        let offset = filter.offset.unwrap_or(0).clamp(0, 100_000);
        let statuses: Option<Vec<&'static str>> = (!filter.statuses.is_empty()).then(|| {
            filter
                .statuses
                .iter()
                .copied()
                .map(OrgChangeStatus::as_db)
                .collect()
        });
        let kind = filter.kind.map(OrgChangeKind::as_db);
        let drafted_by = filter.drafted_by;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let access = match filter.confined_to {
                    Some(actor) => {
                        let access = console_platform_authz::cedar_pbac::visible::load_facts(
                            tx,
                            org,
                            *actor.as_uuid(),
                        )
                        .await?;
                        confined_people(&access)?.map(|_| access)
                    }
                    None => None,
                };
                // A confined reader's page is cut after its scope filter, so the
                // total counts only the requests it may read.
                let (sql_limit, sql_offset) = if access.is_some() {
                    (i64::MAX, 0)
                } else {
                    (limit, offset)
                };
                let rows = sqlx::query(SELECT_REQUEST_PAGE)
                    .bind(&statuses)
                    .bind(kind)
                    .bind(drafted_by)
                    .bind(sql_limit)
                    .bind(sql_offset)
                    .bind(filter.effective_from)
                    .bind(filter.effective_to)
                    .bind(&filter.target_ref)
                    .fetch_all(tx.as_mut())
                    .await?;
                let (rows, total) = if let Some(access) = &access {
                    let mut kept = Vec::new();
                    for row in rows {
                        let request = request_row(&row)?;
                        if super::draft_admission::reads_request(
                            access,
                            org,
                            &request.target,
                            &request.proposal,
                        )? {
                            kept.push(row);
                        }
                    }
                    let total = i64::try_from(kept.len()).unwrap_or(i64::MAX);
                    let page = kept
                        .into_iter()
                        .skip(usize::try_from(offset).unwrap_or(0))
                        .take(usize::try_from(limit).unwrap_or(0))
                        .collect();
                    (page, total)
                } else {
                    let total: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM org_change_requests \
                         WHERE ($1::text[] IS NULL OR status = ANY($1)) \
                           AND ($2::text IS NULL OR kind = $2) \
                           AND ($3::uuid IS NULL OR drafted_by = $3) \
                           AND ($4::date IS NULL OR effective_date >= $4) \
                           AND ($5::date IS NULL OR effective_date <= $5) \
                           AND ($6::text IS NULL OR target_ref = $6)",
                    )
                    .bind(&statuses)
                    .bind(kind)
                    .bind(drafted_by)
                    .bind(filter.effective_from)
                    .bind(filter.effective_to)
                    .bind(&filter.target_ref)
                    .fetch_one(tx.as_mut())
                    .await?;
                    (rows, total)
                };
                let mut items = Vec::with_capacity(rows.len());
                let now = OffsetDateTime::now_utc();
                let at = apply_time_in_tx(tx, org, now).await?;
                for row in &rows {
                    let mut summary = summary_from_row(tx, row, at, now).await?;
                    if access.is_some() {
                        summary.drafted_by_name = None;
                    }
                    items.push(summary);
                }
                Ok(OrgChangePage { items, total })
            })
        })
        .await
    }

    pub async fn get(&self, id: Uuid) -> Result<OrgChangeDetail, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                load_detail(tx, id)
                    .await?
                    // RLS conceals other tenants' rows: out-of-scope is
                    // indistinguishable from absent (deny-by-omission).
                    .ok_or_else(|| {
                        KernelError::not_found("org-change request was not found").into()
                    })
            })
        })
        .await
    }

    /// The legal entity list = active member orgs of every group the actor holds a
    /// live grant for (fail-closed empty; design gap-analysis §2).
    ///
    /// L5-ORG: each row also carries Company/OrgUnit canonical reference fields
    /// on the preserved `/api/v1/org-entities` namespace (no parallel `/companies`).
    pub async fn org_entities(
        &self,
        actor: UserId,
    ) -> Result<Vec<OrgEntitySummary>, PgOrgChangeError> {
        let group_ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT grants.group_id \
             FROM group_role_grants_for_user($1) AS grants \
             JOIN groups g ON g.id = grants.group_id \
             WHERE g.status = 'ACTIVE' \
             ORDER BY grants.group_id",
        )
        .bind(*actor.as_uuid())
        // rls-arming: ok identity-only SECURITY DEFINER grants resolver + safe groups metadata
        .fetch_all(&self.pool)
        .await?;
        let mut by_org = std::collections::BTreeMap::new();
        for group_id in group_ids {
            for member in
                console_platform_group::group_member_orgs(&self.pool, group_id, actor).await?
            {
                by_org.insert(
                    *member.org_id.as_uuid(),
                    (member.slug, member.name, member.status, member.org_id),
                );
            }
        }
        let mut out = Vec::with_capacity(by_org.len());
        for (org_uuid, (slug, name, status, org_id)) in by_org {
            // company_revisions / org_unit_source_bindings / regions / branches
            // are FORCE RLS — arm app.current_org per member tenant (not the
            // bare pool used for the identity-only grants resolver above).
            let (company_resolved, org_units) = with_org_conn(&self.pool, org_id, |tx| {
                Box::pin(async move {
                    // SELECT-only: writer-ownership does not charge reads.
                    // Tenant identity resolves without a retired company revision.
                    // Kept local so this adapter never depends on the Company
                    // owner adapter (adapter→adapter is illegal).
                    let company_resolved: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM organizations WHERE id = $1)",
                    )
                    .bind(*org_id.as_uuid())
                    .fetch_one(tx.as_mut())
                    .await?;
                    let org_units = load_org_unit_references_tx(tx, org_id).await?;
                    Ok::<_, PgOrgChangeError>((company_resolved, org_units))
                })
            })
            .await?;
            out.push(OrgEntitySummary {
                org_id: org_uuid,
                slug,
                name,
                status,
                company_id: org_uuid,
                company_resolution_status: if company_resolved {
                    CanonicalResolutionStatus::Resolved
                } else {
                    CanonicalResolutionStatus::Unbound
                },
                org_units,
            });
        }
        Ok(out)
    }
}
