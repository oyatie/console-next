// SPDX-License-Identifier: LicenseRef-Proprietary
//! The month as it stands: the rows and totals the log shows, whether or not a review froze it.
use super::{AGGREGATE, EVENTS, FLAGS, FlaggedEvent, LogMonth, filters::Filters, page_at};
use crate::{AccessError, AccessResult};
use serde_json::Value;
use sqlx::{FromRow, PgConnection, QueryBuilder, Row};
use time::OffsetDateTime;
use uuid::Uuid;

// Their whole month: one flag counts it, the others count a day.
const PEOPLE_OF_PAGE: &str = " AND (a.actor IS NULL OR a.actor=ANY(ARRAY( \
    SELECT p.actor FROM ordinary_audit_events p WHERE p.org_id=$1 AND p.id=ANY($8))))";

const TOTALS: &str = "(SELECT jsonb_build_object('events',count(*),'flagged',count(*) FILTER(WHERE cardinality(flags)>0), \
    'by_flag',(SELECT jsonb_object_agg(code,COALESCE(n,0)) FROM unnest($6::text[]) code LEFT JOIN \
      (SELECT flag,count(*) AS n FROM matched CROSS JOIN LATERAL unnest(flags) flag GROUP BY flag) c ON c.flag=code)) FROM matched)";

pub(in crate::log_review) struct View<'a> {
    pub as_of: OffsetDateTime,
    pub search: Option<String>,
    pub filters: &'a Filters,
    pub flagged: bool,
}

impl LogMonth {
    /// One page of the view, and its totals when asked for.
    pub(in crate::log_review) async fn read(
        &self,
        conn: &mut PgConnection,
        view: &View<'_>,
        cursor: Option<(OffsetDateTime, Uuid)>,
        limit: i64,
        totals: bool,
    ) -> AccessResult<(Option<Value>, Vec<FlaggedEvent>)> {
        let as_of = Some(view.as_of);
        let mut sql = QueryBuilder::new(EVENTS);
        if !totals && !view.flagged && view.search.is_none() {
            let page = page_at(conn, self, cursor, limit, as_of, view.filters).await?;
            let ids: Vec<_> = page.iter().map(|row| row.event_id).collect();
            sql.push(PEOPLE_OF_PAGE).push(AGGREGATE).push(FLAGS).push(
                " SELECT event_id,created_at,flags FROM flagged WHERE event_id=ANY($8) ORDER BY created_at,event_id",
            );
            let rows = self.bind(&mut sql, as_of).bind(ids);
            let rows = rows.fetch_all(conn).await?;
            let rows = rows.iter().map(FlaggedEvent::from_row);
            return Ok((None, rows.collect::<Result<_, _>>()?));
        }
        sql.push(AGGREGATE).push(FLAGS);
        if view.search.is_some() || view.filters.active() {
            sql.push(", matched AS (SELECT f.* FROM flagged f JOIN ordinary_audit_events a ON a.org_id=$1 AND a.id=f.event_id \
                AND a.created_at >= $2 AND a.created_at < $3 WHERE true ")
                .push(include_str!("filters.sql"))
                .push(include_str!("search.sql").replace("{outcome}", include_str!("outcome.sql")))
                .push(")");
        } else {
            sql.push(", matched AS (SELECT * FROM flagged)");
        }
        sql.push(" SELECT ")
            .push(if totals { TOTALS } else { "NULL::jsonb" })
            .push(" AS totals,COALESCE((SELECT jsonb_agg(page ORDER BY created_at,event_id) FROM ( \
                SELECT event_id,created_at,flags FROM matched \
                WHERE ($10::timestamptz IS NULL OR (created_at,event_id)>($10,$11)) AND (NOT $12 OR cardinality(flags)>0) \
                ORDER BY created_at,event_id LIMIT $13) page),'[]'::jsonb) AS items");
        let row = self
            .bind(&mut sql, as_of)
            .bind(view.filters.value(&self.rules.time_zone))
            .bind(view.search.as_deref())
            .bind(cursor.map(|c| c.0))
            .bind(cursor.map(|c| c.1))
            .bind(view.flagged)
            .bind(limit)
            .fetch_one(conn)
            .await?;
        let rows = serde_json::from_value(row.try_get("items")?).map_err(AccessError::internal)?;
        Ok((row.try_get("totals")?, rows))
    }
}
