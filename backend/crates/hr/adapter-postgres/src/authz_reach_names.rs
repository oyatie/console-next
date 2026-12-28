// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a reach ends at within one workplace, for a paper that must not pass for the whole workplace.
use sqlx::{Postgres, QueryBuilder, Transaction};
use uuid::Uuid;

use super::reach::{HrReach, place_in_reach, push_sited_subtree};
use crate::HrError;

/// The departments of `workplace` that all of `reaches` together end at: the topmost ones held in each. Empty when
/// every reach covers the whole workplace.
///
/// # Errors
/// The database failing.
pub async fn departments_in_reach(
    tx: &mut Transaction<'_, Postgres>,
    reaches: &[&HrReach],
    workplace: Uuid,
) -> Result<Vec<String>, HrError> {
    let mut confined = Vec::new();
    for reach in reaches {
        if let HrReach::Within { scope, .. } = reach
            && !scope.units.is_empty()
            && !place_in_reach(tx, reach, None, Some(workplace), None).await?
        {
            confined.push(scope.units.as_slice());
        }
    }
    if confined.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = QueryBuilder::<Postgres>::new(
        "SELECT u.name FROM (SELECT DISTINCT ON (org_unit_id) org_unit_id, attributes->>'name' AS name \
           FROM org_unit_revisions WHERE org_unit_id = ANY(",
    );
    q.push_bind(confined.concat());
    q.push(") ORDER BY org_unit_id, version DESC) u WHERE u.name <> ''");
    for units in confined {
        q.push(" AND (u.org_unit_id, ");
        q.push_bind(workplace);
        q.push("::uuid) IN ");
        push_sited_subtree(&mut q, units, "wp");
    }
    q.push(" ORDER BY u.name");
    Ok(q.build_query_scalar().fetch_all(tx.as_mut()).await?)
}
