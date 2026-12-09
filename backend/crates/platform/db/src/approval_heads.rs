// SPDX-License-Identifier: LicenseRef-Proprietary
//! Shared dated head-appointment resolution for policy-driven approval steps.
use std::collections::{HashMap, HashSet};

use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadResolverKind {
    OrgUnitHead,
    ParentUnitHead,
    WorkplaceHead,
}

impl HeadResolverKind {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ORG_UNIT_HEAD" => Some(Self::OrgUnitHead),
            "PARENT_UNIT_HEAD" => Some(Self::ParentUnitHead),
            "WORKPLACE_HEAD" => Some(Self::WorkplaceHead),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OrgUnitHead => "ORG_UNIT_HEAD",
            Self::ParentUnitHead => "PARENT_UNIT_HEAD",
            Self::WorkplaceHead => "WORKPLACE_HEAD",
        }
    }

    #[must_use]
    pub const fn default_role_key(self) -> &'static str {
        match self {
            Self::OrgUnitHead => "org_unit_head",
            Self::ParentUnitHead => "parent_unit_head",
            Self::WorkplaceHead => "workplace_head",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoHeadRule {
    Any,
    All,
}

impl CoHeadRule {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        if raw == "ALL" { Self::All } else { Self::Any }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeadResolutionAnchor {
    pub org_unit_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedHeadStep {
    pub assigned_user_id: Option<Uuid>,
    pub eligible_user_ids: Option<Vec<Uuid>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ResolveHeadError {
    #[error("{0}")]
    Unresolved(String),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ActiveHeadRow {
    id: Uuid,
    head_role: String,
    acting_for_appointment_id: Option<Uuid>,
    active_user_id: Option<Uuid>,
}

async fn parent_org_unit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    org_unit_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT attributes->>'parent_id' FROM org_unit_revisions \
         WHERE org_id = $1 AND org_unit_id = $2 ORDER BY version DESC LIMIT 1",
    )
    .bind(org_id)
    .bind(org_unit_id)
    .fetch_optional(tx.as_mut())
    .await?
    .flatten();
    Ok(raw
        .and_then(|s| Uuid::parse_str(s.trim()).ok())
        .filter(|id| *id != org_id))
}

/// Walks `org_unit_placements` and parent revisions to locate the active workplace.
pub async fn resolve_workplace_for_org_unit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    org_unit_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut cursor = org_unit_id;
    let mut visited = HashSet::new();
    for _ in 0..32 {
        if !visited.insert(cursor) {
            break;
        }
        let workplace_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT workplace_id FROM org_unit_placements \
             WHERE org_id = $1 AND org_unit_id = $2 AND valid_to IS NULL \
               AND workplace_id IS NOT NULL LIMIT 1",
        )
        .bind(org_id)
        .bind(cursor)
        .fetch_optional(tx.as_mut())
        .await?
        .flatten();
        if workplace_id.is_some() {
            return Ok(workplace_id);
        }
        let Some(next) = parent_org_unit_in_tx(tx, org_id, cursor).await? else {
            break;
        };
        cursor = next;
    }
    Ok(None)
}

/// Resolves concrete approval step assignments for a head-based policy step on `today_kst`.
pub async fn resolve_head_steps_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    resolver: HeadResolverKind,
    anchor: HeadResolutionAnchor,
    today_kst: Date,
    allow_acting_head: bool,
    co_head_rule: CoHeadRule,
) -> Result<Vec<ResolvedHeadStep>, ResolveHeadError> {
    let (target_kind, target_id) = match resolver {
        HeadResolverKind::OrgUnitHead => {
            let unit_id = anchor.org_unit_id.ok_or_else(|| {
                ResolveHeadError::Unresolved("org unit anchor is required for ORG_UNIT_HEAD".into())
            })?;
            ("ORG_UNIT", unit_id)
        }
        HeadResolverKind::ParentUnitHead => {
            let unit_id = anchor.org_unit_id.ok_or_else(|| {
                ResolveHeadError::Unresolved(
                    "org unit anchor is required for PARENT_UNIT_HEAD".into(),
                )
            })?;
            let parent_id = parent_org_unit_in_tx(tx, org_id, unit_id)
                .await?
                .ok_or_else(|| {
                    ResolveHeadError::Unresolved(
                        "parent org unit could not be resolved for PARENT_UNIT_HEAD".into(),
                    )
                })?;
            ("ORG_UNIT", parent_id)
        }
        HeadResolverKind::WorkplaceHead => {
            let workplace_id = match anchor.workplace_id {
                Some(id) => Some(id),
                None => match anchor.org_unit_id {
                    Some(uid) => resolve_workplace_for_org_unit_in_tx(tx, org_id, uid).await?,
                    None => None,
                },
            }
            .ok_or_else(|| {
                ResolveHeadError::Unresolved(
                    "workplace anchor is required for WORKPLACE_HEAD".into(),
                )
            })?;
            ("WORKPLACE", workplace_id)
        }
    };

    let rows: Vec<ActiveHeadRow> = sqlx::query_as(
        "SELECT a.id, a.head_role, a.acting_for_appointment_id, u.id AS active_user_id \
         FROM org_unit_head_appointments a \
         LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by AND s.org_id = a.org_id \
         LEFT JOIN LATERAL ( \
           SELECT usr.id FROM users usr \
           WHERE usr.org_id = a.org_id AND usr.employee_id = a.employee_id AND usr.is_active = true \
           ORDER BY usr.created_at ASC, usr.id ASC LIMIT 1 \
         ) u ON true \
         WHERE a.org_id = $1 AND a.target_kind = $2 AND a.target_id = $3 \
           AND a.valid_from <= $4 AND (a.valid_to IS NULL OR a.valid_to >= $4) \
           AND (a.superseded_by IS NULL OR s.valid_from > $4) \
         ORDER BY CASE a.head_role WHEN 'PRIMARY' THEN 0 WHEN 'CO_HEAD' THEN 1 ELSE 2 END, \
                  a.valid_from DESC, a.created_at DESC, a.id ASC",
    )
    .bind(org_id)
    .bind(target_kind)
    .bind(target_id)
    .bind(today_kst)
    .fetch_all(tx.as_mut())
    .await?;

    let users = select_head_users(&rows, allow_acting_head, co_head_rule, resolver.as_str())
        .map_err(ResolveHeadError::Unresolved)?;
    Ok(expand_head_steps(users, co_head_rule))
}

fn select_head_users(
    rows: &[ActiveHeadRow],
    allow_acting_head: bool,
    co_head_rule: CoHeadRule,
    resolver_label: &str,
) -> Result<Vec<Uuid>, String> {
    let mut primaries = Vec::new();
    let mut co_heads = Vec::new();
    let mut targeted_acting: HashMap<Uuid, Vec<&ActiveHeadRow>> = HashMap::new();
    let mut untargeted_acting = Vec::new();
    for row in rows {
        match row.head_role.as_str() {
            "PRIMARY" => primaries.push(row),
            "CO_HEAD" => co_heads.push(row),
            "ACTING" if allow_acting_head => match row.acting_for_appointment_id {
                Some(pid) => targeted_acting.entry(pid).or_default().push(row),
                None => untargeted_acting.push(row),
            },
            _ => {}
        }
    }
    let mut slots: Vec<&ActiveHeadRow> = Vec::new();
    let mut matched = HashSet::new();
    for group in [&primaries, &co_heads] {
        for holder in group {
            if let Some(subs) = targeted_acting.get(&holder.id) {
                matched.insert(holder.id);
                slots.extend(subs.iter().copied());
            } else {
                slots.push(holder);
            }
        }
    }
    if allow_acting_head {
        slots.extend(untargeted_acting);
        for row in rows {
            if row.head_role == "ACTING"
                && let Some(pid) = row.acting_for_appointment_id
                && !matched.contains(&pid)
            {
                slots.push(row);
            }
        }
    }
    if slots.is_empty() {
        return Err(format!(
            "no active head appointment found for {resolver_label}"
        ));
    }
    let mut seen = HashSet::new();
    let mut users = Vec::new();
    for slot in &slots {
        match slot.active_user_id {
            Some(uid) if seen.insert(uid) => users.push(uid),
            Some(_) => {}
            None if co_head_rule == CoHeadRule::All => {
                return Err(format!(
                    "active head lacks a linked active user for {resolver_label}"
                ));
            }
            None => {}
        }
    }
    if users.is_empty() {
        return Err(format!(
            "active heads have no linked active user for {resolver_label}"
        ));
    }
    Ok(users)
}

fn expand_head_steps(heads: Vec<Uuid>, co_head_rule: CoHeadRule) -> Vec<ResolvedHeadStep> {
    match co_head_rule {
        CoHeadRule::All => heads
            .into_iter()
            .map(|uid| ResolvedHeadStep {
                assigned_user_id: Some(uid),
                eligible_user_ids: Some(vec![uid]),
            })
            .collect(),
        CoHeadRule::Any => vec![ResolvedHeadStep {
            assigned_user_id: heads.first().copied(),
            eligible_user_ids: Some(heads),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: u128, role: &str, acting_for: Option<u128>, user: Option<u128>) -> ActiveHeadRow {
        ActiveHeadRow {
            id: Uuid::from_u128(id),
            head_role: role.to_owned(),
            acting_for_appointment_id: acting_for.map(Uuid::from_u128),
            active_user_id: user.map(Uuid::from_u128),
        }
    }

    #[test]
    fn acting_substitution_dedupe_and_co_head_rules_work() {
        let rows = vec![
            r(1, "PRIMARY", None, Some(10)),
            r(2, "CO_HEAD", None, Some(20)),
            r(3, "ACTING", Some(1), Some(30)),
            r(4, "ACTING", None, Some(40)),
            r(5, "ACTING", None, Some(20)),
        ];
        let allowed = select_head_users(&rows, true, CoHeadRule::Any, "ORG_UNIT_HEAD").unwrap();
        assert_eq!(
            allowed,
            vec![
                Uuid::from_u128(30),
                Uuid::from_u128(20),
                Uuid::from_u128(40)
            ]
        );
        let any_steps = expand_head_steps(allowed.clone(), CoHeadRule::Any);
        assert_eq!(any_steps.len(), 1);
        assert_eq!(any_steps[0].assigned_user_id, Some(Uuid::from_u128(30)));
        assert_eq!(any_steps[0].eligible_user_ids.as_ref(), Some(&allowed));
        let all_steps = expand_head_steps(allowed, CoHeadRule::All);
        assert_eq!(all_steps.len(), 3);
        let no_acting = select_head_users(&rows, false, CoHeadRule::All, "ORG_UNIT_HEAD").unwrap();
        assert_eq!(no_acting, vec![Uuid::from_u128(10), Uuid::from_u128(20)]);
    }

    #[test]
    fn vacant_and_unlinked_heads_fail_closed() {
        assert!(select_head_users(&[], true, CoHeadRule::Any, "ORG_UNIT_HEAD").is_err());
        let acting_only = vec![r(1, "ACTING", None, Some(10))];
        assert!(select_head_users(&acting_only, false, CoHeadRule::Any, "ORG_UNIT_HEAD").is_err());
        assert_eq!(
            select_head_users(&acting_only, true, CoHeadRule::Any, "ORG_UNIT_HEAD").unwrap(),
            vec![Uuid::from_u128(10)]
        );
        let unlinked = vec![r(1, "PRIMARY", None, Some(10)), r(2, "CO_HEAD", None, None)];
        assert!(select_head_users(&unlinked, true, CoHeadRule::All, "ORG_UNIT_HEAD").is_err());
        assert_eq!(
            select_head_users(&unlinked, true, CoHeadRule::Any, "ORG_UNIT_HEAD").unwrap(),
            vec![Uuid::from_u128(10)]
        );
    }
}
