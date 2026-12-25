// SPDX-License-Identifier: LicenseRef-Proprietary
//! The org tree reads: the flat unit list and one unit with its history and members.
use crate::*;
use sqlx::QueryBuilder;

impl PgOrgChangeStore {
    /// The caller's org tree as a flat list: the Company root, then every
    /// Site/Department/Team head (dissolved units included, marked so), in the
    /// chart's tree order. RLS confines it to the caller's tenant; a `confined`
    /// actor whose `org_change_read` grants stop short of the tenant gets only the
    /// units inside them, and the root and headcounts count only the people there.
    /// Read-only support sessions have no tenant actor and receive no draft destinations.
    pub async fn list_org_units(
        &self,
        actor: Option<UserId>,
        confined: bool,
    ) -> Result<OrgUnitListView, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let access = match actor {
                    Some(actor) => Some(
                        console_platform_authz::cedar_pbac::visible::load_facts(
                            tx,
                            org,
                            *actor.as_uuid(),
                        )
                        .await?,
                    ),
                    None => None,
                };
                let people = match (&access, confined) {
                    (Some(access), true) => confined_people(access)?,
                    (None, true) => {
                        return Err(KernelError::forbidden("a confined read needs an actor").into());
                    }
                    (_, false) => None,
                };
                let visible = match &people {
                    Some(people) => Some(visible_headcounts(tx, people).await?),
                    None => None,
                };
                let mut items = Vec::new();
                if let Some(mut root) = company_root(tx, org).await? {
                    if let Some((total, _)) = &visible {
                        root.headcount = *total;
                    }
                    items.push(root);
                }
                let counts = match visible {
                    Some((_, counts)) => counts,
                    None => unit_headcounts(tx).await?,
                };
                let positions = unit_positions(tx).await?;
                let rows = sqlx::query(latest_revision_sql!(""))
                    .fetch_all(tx.as_mut())
                    .await?;
                let mut heads = Vec::with_capacity(rows.len());
                for row in &rows {
                    heads.extend(unit_head_from_row(row)?);
                }
                if let (Some(access), Some(_)) = (&access, &people) {
                    let mut kept = Vec::with_capacity(heads.len());
                    for head in heads {
                        if sees_unit(access, org, head.id)? {
                            kept.push(head);
                        }
                    }
                    heads = kept;
                }
                // The chart's order, so every picker lists units as the chart shows them.
                for head in in_tree_order(heads, &positions) {
                    let headcount = counts.get(&head.id).copied().unwrap_or(0);
                    items.push(head_view(head, org, headcount));
                }
                let mut draftable_ids = Vec::new();
                if let (Some(actor), Some(access)) = (actor, &access) {
                    for unit in &items {
                        if unit.status == OrgUnitStatus::Active
                            && super::draft_admission::allows(
                                access,
                                org,
                                actor,
                                console_platform_authz::Feature::OrgChangeDraft,
                                &OrgChangeTarget {
                                    kind: TargetKind::OrgUnit,
                                    target_ref: unit.id.to_string(),
                                    label: unit.name.clone(),
                                },
                            )?
                        {
                            draftable_ids.push(unit.id);
                        }
                    }
                }
                Ok(OrgUnitListView {
                    items,
                    draftable_ids,
                })
            })
        })
        .await
    }

    /// The names from the unit below the workplace down to `id`, as far up as the list above shows
    /// this reader each unit; empty for a workplace's own unit.
    pub async fn org_unit_path(
        &self,
        actor: UserId,
        confined: bool,
        id: Uuid,
    ) -> Result<Vec<String>, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let access = if confined {
                    Some(
                        console_platform_authz::cedar_pbac::visible::load_facts(
                            tx,
                            org,
                            *actor.as_uuid(),
                        )
                        .await?,
                    )
                } else {
                    None
                };
                let mut names = Vec::new();
                let mut next = Some(id);
                // Units never form a circle; the limit only keeps bad data from holding the connection.
                while let Some(id) = next.filter(|_| names.len() < 32) {
                    if let Some(access) = &access
                        && !sees_unit(access, org, id)?
                    {
                        break;
                    }
                    let Some(head) = load_unit_head(tx, id).await? else {
                        break;
                    };
                    if head.kind != OrgUnitKind::Department {
                        break;
                    }
                    names.push(head.name);
                    next = head.parent_id;
                }
                names.reverse();
                Ok(names)
            })
        })
        .await
    }

    /// One node: head + revision history (newest first) + active members.
    /// The Company root id is accepted; anything else not visible is 404. A unit
    /// outside the grants of `confined_to` is 404 too, and for that reader the
    /// members, headcount and head names are only the people its grants reach.
    pub async fn get_org_unit(
        &self,
        id: Uuid,
        confined_to: Option<UserId>,
    ) -> Result<OrgUnitDetailView, PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let not_found =
                    || PgOrgChangeError::from(KernelError::not_found("org unit was not found"));
                let is_root = id == *org.as_uuid();
                let people = match confined_to {
                    Some(actor) => {
                        let access = console_platform_authz::cedar_pbac::visible::load_facts(
                            tx,
                            org,
                            *actor.as_uuid(),
                        )
                        .await?;
                        let people = confined_people(&access)?;
                        if people.is_some() && !is_root && !sees_unit(&access, org, id)? {
                            return Err(not_found());
                        }
                        people
                    }
                    None => None,
                };
                let (mut head, mut revisions) = if is_root {
                    let head = company_root(tx, org).await?.ok_or_else(not_found)?;
                    // Legal revision history is on the entity record, not the tenant root.
                    let revisions = Vec::new();

                    (head, revisions)
                } else {
                    let head = load_unit_head(tx, id).await?.ok_or_else(not_found)?;
                    let kind = head.kind;
                    let headcount = unit_members(tx, id).await?;
                    let rows = sqlx::query(
                        "SELECT r.version, r.attributes, r.actor_id, \
                         u.display_name AS actor_name, r.created_at, h.name AS head_name, a.actor_kind, a.command_id \
                         FROM org_unit_revisions r LEFT JOIN person_accounts_current u ON u.id = r.actor_id \
                         LEFT JOIN person_employees_current h ON h.id::text = r.attributes->>'head_employee_id' \
                         LEFT JOIN LATERAL (SELECT a.actor_kind, a.command_id FROM ordinary_audit_events a \
                           WHERE a.org_id = r.org_id AND a.target_type = 'org_unit' \
                             AND a.target_id = r.org_unit_id::text AND a.actor = r.actor_id \
                             AND a.created_at = r.created_at AND (a.outcome IS NULL OR a.outcome = 'ALLOWED') \
                           ORDER BY (a.command_id = r.command_id) DESC NULLS LAST, a.id DESC LIMIT 1) a ON true \
                         WHERE r.org_unit_id = $1 ORDER BY r.version DESC",
                    )
                    .bind(id)
                    .fetch_all(tx.as_mut())
                    .await?;
                    let mut revisions = Vec::with_capacity(rows.len());
                    for row in &rows {
                        let attributes: Value = row.try_get("attributes")?;
                        let created_at: OffsetDateTime = row.try_get("created_at")?;
                        let parent_id = attr_text(&attributes, "parent_id")
                            .and_then(|v| Uuid::parse_str(&v).ok())
                            .or_else(|| (kind == OrgUnitKind::Site).then_some(*org.as_uuid()));
                        revisions.push(OrgUnitRevisionView {
                            version: row.try_get("version")?,
                            name: attr_text(&attributes, "name").unwrap_or_default(),
                            parent_id,
                            status: if attr_text(&attributes, "status").as_deref()
                                == Some("dissolved")
                            {
                                OrgUnitStatus::Dissolved
                            } else {
                                OrgUnitStatus::Active
                            },
                            effective_from: attr_date(&attributes, created_at),
                            actor_id: row.try_get("actor_id")?,
                            actor_name: row.try_get("actor_name")?,
                            actor_kind: row.try_get("actor_kind")?,
                            command_id: row.try_get("command_id")?,
                            created_at,
                            code: attr_text(&attributes, "code"),
                            head_employee_id: attr_uuid(&attributes, "head_employee_id"),
                            head_name: row.try_get("head_name")?,
                            merged_into: attr_uuid(&attributes, "merged_into"),
                        });
                    }
                    (head_view(head, org, headcount), revisions)
                };
                let mut q = QueryBuilder::<Postgres>::new(
                    "SELECT e.id, e.name, e.employee_number, e.position, title.label AS title, \
                     count(*) OVER () AS total FROM person_employees_current e \
                     LEFT JOIN job_titles title ON title.org_id=e.org_id AND title.id=e.position_kind_id \
                     LEFT JOIN employment_resolved_assignments ea ON ea.org_id=e.org_id AND ea.employee_id=e.id \
                     WHERE entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AND (",
                );
                q.push_bind(is_root);
                q.push(" OR e.org_unit_id = ");
                q.push_bind(id);
                q.push(" OR e.org_unit = ");
                q.push_bind(id.to_string());
                q.push(") AND ");
                match &people {
                    Some(people) => people.push(&mut q),
                    None => {
                        q.push("TRUE");
                    }
                }
                q.push(" ORDER BY e.name, e.id LIMIT 200");
                let member_rows = q.build().fetch_all(tx.as_mut()).await?;
                let mut items = Vec::with_capacity(member_rows.len());
                for row in &member_rows {
                    items.push(OrgUnitMemberView {
                        employee_id: row.try_get("id")?,
                        name: row.try_get("name")?,
                        employee_number: row.try_get("employee_number")?,
                        position: row.try_get("position")?,
                        title: row.try_get("title")?,
                        since: None,
                    });
                }
                if let Some(people) = &people {
                    head.headcount = match member_rows.first() {
                        Some(row) => row.try_get("total")?,
                        None => 0,
                    };
                    let heads = revisions.iter().filter_map(|r| r.head_employee_id).collect();
                    let seen = visible_ids(tx, people, heads).await?;
                    for revision in &mut revisions {
                        revision.actor_name = None;
                        if revision.head_employee_id.is_some_and(|h| !seen.contains(&h)) {
                            revision.head_name = None;
                            revision.head_employee_id = None;
                        }
                    }
                }
                let headcount = head.headcount;
                Ok(OrgUnitDetailView {
                    head,
                    revisions,
                    members: OrgUnitMembersView { headcount, items },
                })
            })
        })
        .await
    }
}
