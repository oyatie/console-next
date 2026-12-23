// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the calculated earning items were paid at, for whoever reviews the run.
use console_payroll_domain::earnings::{Earnings, Item, StatementItem};
use serde::Serialize;
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

use super::PayrollLineSummary;
use crate::PgPayrollError;

#[derive(Debug, Clone, Serialize)]
pub struct EarningReview {
    #[serde(flatten)]
    row: StatementItem,
    /// The rate, time and rounding behind the row, as the verified source states them.
    items: Vec<Item>,
}

/// A line, its calculated items and the earnings of its verified source.
type CalculatedItems = (Uuid, Json<Vec<StatementItem>>, Option<Value>);

/// Rows never carry the terms of a source that no longer gives them.
fn review(rows: Vec<StatementItem>, source: Option<Value>) -> Vec<EarningReview> {
    let mut items: HashMap<String, Item> = source
        .and_then(|source| serde_json::from_value::<Earnings>(source).ok())
        .filter(|source| source.statement().is_ok_and(|(_, stated)| stated == rows))
        .into_iter()
        .flat_map(|source| source.items)
        .map(|item| (item.code.clone(), item))
        .collect();
    rows.into_iter()
        .map(|row| EarningReview {
            items: row
                .codes
                .iter()
                .filter_map(|code| items.remove(code))
                .collect(),
            row,
        })
        .collect()
}

pub(super) async fn attach_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    lines: &mut [PayrollLineSummary],
) -> Result<(), PgPayrollError> {
    let ids: Vec<Uuid> = lines.iter().map(|line| line.id).collect();
    let rows: Vec<CalculatedItems> = sqlx::query_as(
        "SELECT l.id, plc.earning_items, (SELECT w.figures->'earnings' FROM payroll_wage_sources w \
                WHERE (w.org_id,w.run_id,w.employee_id)=(l.org_id,l.run_id,l.employee_id) \
                ORDER BY w.revision DESC LIMIT 1) \
         FROM payroll_draft_lines l \
         JOIN payroll_current_line_calculations c ON (c.org_id,c.run_id,c.line_id)=(l.org_id,l.run_id,l.id) \
         JOIN payroll_line_calculations plc ON plc.id=c.id \
         WHERE l.run_id=$1 AND l.id=ANY($2) AND plc.earning_items IS NOT NULL",
    )
    .bind(run_id)
    .bind(ids)
    .fetch_all(tx.as_mut())
    .await?;
    let mut reviews: HashMap<Uuid, Vec<EarningReview>> = rows
        .into_iter()
        .map(|(id, rows, source)| (id, review(rows.0, source)))
        .collect();
    for line in lines {
        line.earning_items = reviews.remove(&line.id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Items settled together stay one amount with the terms of each; an amount the source no
    /// longer gives is shown alone.
    #[test]
    fn a_row_states_the_terms_of_its_own_codes_only_while_the_source_still_gives_it() {
        let source = json!({"subtotal_rounding":"NEAREST_WON","items":[
            {"bucket":"PREMIUM","code":"night","rate_won":10001,"supplement_won":0,"divisor":1,
             "units_micros":500000,"factor_bps":5000,"rounding":"EXACT"},
            {"bucket":"BASE","code":"salary","rate_won":3000000,"supplement_won":0,"divisor":1,
             "units_micros":1000000,"factor_bps":10000,"rounding":"EXACT"},
            {"bucket":"PREMIUM","code":"extended","rate_won":10001,"supplement_won":0,"divisor":1,
             "units_micros":500000,"factor_bps":15000,"rounding":"EXACT"}
        ]});
        let earnings: Earnings = serde_json::from_value(source.clone()).unwrap();
        let (_, rows) = earnings.statement().unwrap();
        let shown = json!(review(rows.clone(), Some(source.clone())));
        let items = &source["items"];
        assert_eq!(
            shown,
            json!([
                {"bucket":"BASE","codes":["salary"],"amount_won":3000000,"items":[items[1]]},
                {"bucket":"PREMIUM","codes":["night","extended"],"amount_won":10001,
                 "items":[items[0],items[2]]}
            ])
        );
        let mut moved = source;
        moved["items"][1]["rate_won"] = json!(3000001);
        for source in [Some(moved), Some(json!({})), None] {
            let shown = json!(review(rows.clone(), source));
            assert_eq!(shown[0]["amount_won"], 3000000);
            assert_eq!(shown[0]["items"], json!([]));
        }
    }
}
