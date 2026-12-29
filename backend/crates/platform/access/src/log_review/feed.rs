// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant-wide Cedar-gated access-log projection; personal snapshots stay private.
use console_kernel_core::OrgId;
use console_platform_authz::{Principal, access::Level};
use console_platform_db::with_audits;
use console_platform_request_context::audit_context::access_log::{AccessRecord, access_event};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use super::{
    list::{self, filters::Filters, live::View},
    record::require,
};
use crate::{AccessError, AccessResult, AccessService, Refusal};

// Bound per-row substring work while allowing names, identifiers and export purposes.
const MAX_SEARCH_CHARS: usize = 200;

#[cfg(test)]
mod tests;

type Cursor = (OffsetDateTime, OffsetDateTime, Uuid);

#[derive(Debug, Deserialize)]
pub struct Query {
    pub period: Option<String>,
    pub search: Option<String>,
    #[serde(flatten)]
    pub filters: Filters,
    #[serde(default)]
    pub flagged: bool,
    /// A further page: its rows without the totals and choices, which the first page brought.
    #[serde(default)]
    pub rows_only: bool,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

impl Query {
    fn validate_search(&self) -> AccessResult<()> {
        if let Some(search) = &self.search
            && (search.chars().take(MAX_SEARCH_CHARS + 1).count() > MAX_SEARCH_CHARS
                || search.chars().any(char::is_control))
        {
            return Err(AccessError::new(
                Refusal::BadRequest,
                "search_invalid",
                format!(
                    "search must contain no control characters and be at most {MAX_SEARCH_CHARS} characters"
                ),
            ));
        }
        Ok(())
    }

    fn search(&self) -> Option<String> {
        self.search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase)
    }

    fn prefix(&self, org: OrgId, period: &str) -> String {
        let search = self
            .search()
            .map(|s| format!("{}~", hex::encode(Sha256::digest(s))))
            .unwrap_or_default();
        format!(
            "{}~{}~{}~{search}{}",
            org,
            period,
            self.flagged,
            self.filters.fingerprint()
        )
    }

    fn cursor(&self, org: OrgId, period: &str) -> AccessResult<Option<Cursor>> {
        self.cursor
            .as_deref()
            .map(|cursor| {
                let invalid =
                    || AccessError::invalid("cursor_invalid", "cursor does not match this query");
                let (as_of, rest) = cursor
                    .strip_prefix(&self.prefix(org, period))
                    .and_then(|s| s.split_once('~'))
                    .ok_or_else(invalid)?;
                let (at, id) = rest.split_once('~').ok_or_else(invalid)?;
                Ok((
                    OffsetDateTime::from_unix_timestamp_nanos(
                        as_of.parse().map_err(|_| invalid())?,
                    )
                    .map_err(|_| invalid())?,
                    OffsetDateTime::from_unix_timestamp_nanos(at.parse().map_err(|_| invalid())?)
                        .map_err(|_| invalid())?,
                    id.parse().map_err(|_| invalid())?,
                ))
            })
            .transpose()
    }
}

/// Read one month with stable `(created_at, id)` keyset paging, and full-month totals unless only rows are asked for.
/// # Errors
/// Cedar refusal, invalid period/limit/cursor, or failed database/access-record storage.
pub async fn get(s: &AccessService, p: Principal, q: Query) -> AccessResult<Value> {
    with_audits::<_, _, AccessError>(&s.pool, p.org_id, move |tx| Box::pin(async move {
        require(tx, &p, Level::View).await?;
        q.validate_search()?;
        let limit = q.limit.unwrap_or(super::MAX_PAGE_SIZE);
        list::validate_limit(limit)?;
        let period = if let Some(period) = &q.period { period.clone() } else {
            let rules = list::Rules::load(tx.as_mut(), p.org_id).await?;
            sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE $1,'YYYY-MM')")
                .bind(rules.time_zone).fetch_one(tx.as_mut()).await?
        };
        let cursor = q.cursor(p.org_id, &period)?;
        // The read's audit row shares transaction now(); exclude that boundary from every page.
        let as_of = if let Some(c) = cursor { c.0 } else {
            sqlx::query_scalar("SELECT now()").fetch_one(tx.as_mut()).await?
        };
        let month = list::LogMonth::load(tx.as_mut(), p.org_id, &period).await?;
        let options = if q.rows_only { None } else { Some(month.filter_options(tx.as_mut(), as_of).await?) };
        q.filters.validate(&period, options.as_ref())?;
        let view = View { as_of, search: q.search(), filters: &q.filters, flagged: q.flagged };
        let (totals, mut keys) = month.read(tx.as_mut(), &view, cursor.map(|c| (c.1,c.2)), limit + 1, !q.rows_only).await?;
        let more = keys.len() > limit as usize;
        keys.truncate(limit as usize);
        let next = keys.last().map(|r| (r.created_at, r.event_id)).filter(|_| more).map(|(at,id)| format!("{}{}~{}~{id}", q.prefix(p.org_id, &period), as_of.unix_timestamp_nanos(), at.unix_timestamp_nanos()));
        let ids: Vec<_> = keys.iter().map(|r| r.event_id).collect();
        let mut sql = sqlx::QueryBuilder::new(format!(
            "SELECT a.id,a.actor,a.created_at,a.occurred_at,CASE WHEN a.emptied_at IS NULL THEN COALESCE(a.actor_display,u.display_name,'') ELSE '' END AS actor_name,a.emptied_at,\
             a.actor_display IS NULL AND audit_actor_erased(a.actor) AS actor_erased,\
             COALESCE(a.principal_type,a.after_snap->>'principal_type','') AS principal_type,a.action,a.target_type,COALESCE((a.after_snap->>'subject_count')::bigint,0) AS subject_count,\
             a.ip,{outcome} AS outcome,a.after_snap->>'export_purpose' AS export_purpose,(a.after_snap->>'row_count')::bigint AS row_count \
             FROM ordinary_audit_events a LEFT JOIN person_accounts_current u ON u.org_id=a.org_id AND u.id=a.actor \
             WHERE a.org_id=$1 AND a.id=ANY($2) ORDER BY a.created_at,a.id", outcome=include_str!("outcome.sql")));
        let rows = sql.build().persistent(false)
            .bind(p.org_id.as_uuid()).bind(ids).fetch_all(tx.as_mut()).await?;
        let mut subjects = BTreeSet::new();
        // Month-wide actor names are personal data returned even on an empty result page.
        for actor in options.iter().flat_map(|o| o["actors"].as_array()).flatten() {
            subjects.insert(serde_json::from_value::<Uuid>(actor["id"].clone()).map_err(AccessError::internal)?);
        }
        let mut items = Vec::with_capacity(rows.len());
        let mut flags: BTreeMap<_,_> = keys.into_iter().map(|key| (key.event_id,key.flags)).collect();
        for row in &rows {
            let id: Uuid = row.try_get("id")?;

            let actor: Option<Uuid> = row.try_get("actor")?;
            subjects.extend(actor);
            items.push(json!({
                "event_id":id,"created_at":row.try_get::<OffsetDateTime,_>("created_at")?.format(&Rfc3339).map_err(AccessError::internal)?,
                "occurred_at":row.try_get::<OffsetDateTime,_>("occurred_at")?.format(&Rfc3339).map_err(AccessError::internal)?,
                "actor_id":actor,"actor_name":row.try_get::<String,_>("actor_name")?,"actor_erased":row.try_get::<bool,_>("actor_erased")?,
                "emptied_at":row.try_get::<Option<OffsetDateTime>,_>("emptied_at")?.map(|at| at.format(&Rfc3339)).transpose().map_err(AccessError::internal)?,
                "principal_type":row.try_get::<String,_>("principal_type")?,"action":row.try_get::<String,_>("action")?,
                "target_type":row.try_get::<String,_>("target_type")?,"subject_count":row.try_get::<i64,_>("subject_count")?,
                "ip":row.try_get::<Option<String>,_>("ip")?,"outcome":row.try_get::<String,_>("outcome")?,
                "export_purpose":row.try_get::<Option<String>,_>("export_purpose")?,"row_count":row.try_get::<Option<i64>,_>("row_count")?,
                "flags":flags.remove(&id).ok_or_else(|| AccessError::internal("unrequested access event"))?}));
        }
        let subjects: Vec<_> = subjects.into_iter().collect();
        let audit = access_event(&p, AccessRecord {action:"access_log.review_read",target_type:"access_log",target_id:period.clone(),
            subject_ids:&subjects,reader_subject:Some(*p.user_id.as_uuid()),details:json!({"period":period,"flagged":q.flagged,"rows":items.len()})})?;
        let mut page = json!({"period":month.period(&period)?,"items":items,"next_cursor":next});
        if let (Some(totals), Some(options)) = (totals, options) {
            page["totals"] = totals;
            page["filter_options"] = options;
        }
        Ok((page,vec![audit]))
    })).await
}
