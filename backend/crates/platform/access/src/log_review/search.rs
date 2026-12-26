// SPDX-License-Identifier: LicenseRef-Proprietary
//! Search the displayed projection after classifying flags over the full month.
use super::{FLAG_CODES, Prepared, filters::Filters};
use crate::AccessResult;
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use time::OffsetDateTime;
use uuid::Uuid;

impl Prepared {
    pub(in crate::log_review) async fn search(
        &mut self,
        conn: &mut PgConnection,
        search: Option<&str>,
        as_of: OffsetDateTime,
        filters: &Filters,
    ) -> AccessResult<()> {
        let flag_matches: Vec<_> = self
            .flagged
            .iter()
            .filter(|r| search.is_some_and(|s| r.flags.iter().any(|f| f.contains(s))))
            .map(|r| r.event_id)
            .collect();
        let mut sql = sqlx::QueryBuilder::new(
            include_str!("search.sql").replace("{outcome}", include_str!("outcome.sql")),
        );
        let matches: Vec<Uuid> = sql
            .build_query_scalar()
            .persistent(false)
            .bind(self.org.as_uuid())
            .bind(self.from)
            .bind(self.to)
            .bind(as_of)
            .bind(search)
            .bind(flag_matches)
            .bind(&self.rules.time_zone)
            .bind(&filters.actor)
            .bind(&filters.action)
            .bind(&filters.target_type)
            .bind(&filters.from)
            .bind(&filters.to)
            .fetch_all(conn)
            .await?;
        let ids: BTreeSet<_> = matches.iter().copied().collect();
        self.flagged.retain(|r| ids.contains(&r.event_id));
        let by_flag: serde_json::Map<_, _> = FLAG_CODES
            .iter()
            .map(|flag| {
                (
                    flag.to_string(),
                    json!(
                        self.flagged
                            .iter()
                            .filter(|r| r.flags.iter().any(|f| f == flag))
                            .count()
                    ),
                )
            })
            .collect();
        self.totals =
            json!({"events":matches.len(),"flagged":self.flagged.len(),"by_flag":by_flag});
        self.matches = Some(matches);
        Ok(())
    }
}
