// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave requests as approval documents: listed to exactly the accounts whose decision the leave
//! store admits, to the employee who filed one, and to whoever decided it.
use super::leave_document::charge_query;
use super::leave_query::{Filter, LeaveRow, counts, rows};
use super::sources::{ProjectedItem, SourcePage, source_catalog};
use super::*;
use crate::wiring::leave_calendar::current_charges_in_tx;
use console_leave_adapter_postgres::decisions::{CurrentCharge, DecisionScope};
use console_platform_authz::cedar_pbac::actions::approval_document_list;
use serde_json::json;
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) const PREFIX: &str = "leave:";

/// The leave request an approval id names (`leave:<uuid>`).
pub(super) fn key(id: &str) -> Option<Uuid> {
    id.strip_prefix(PREFIX)
        .and_then(|raw| Uuid::parse_str(raw).ok())
}

impl LeaveRow {
    fn facts(&self) -> approval_document_list::Facts {
        approval_document_list::Facts {
            read: self.requester || self.participant || self.in_scope,
            requester: self.requester,
            participant: self.participant,
            can_review: self.in_scope && !self.same_person,
            completed: self.status != "pending",
        }
    }

    /// Whether the viewer asked for the leave themselves, on this account or another of theirs.
    pub(super) const fn own(&self) -> bool {
        self.requester || self.same_person
    }

    /// Whether the viewer reads the person as they stand today; whoever once decided reads the request.
    pub(super) const fn current(&self) -> bool {
        self.in_scope || self.own()
    }

    /// Whether approving would deduct more than is left; never of a balance nobody entered.
    pub(super) fn over_balance(&self, charge: Option<i64>) -> bool {
        matches!((charge, self.remaining_micros), (Some(charge), Some(left)) if charge > left)
    }

    /// What approving deducts: the days as they cost now, or the charge on record.
    pub(super) fn charge(&self, now: Option<&CurrentCharge>) -> Option<i64> {
        now.map_or(self.charge_micros, CurrentCharge::micros)
    }

    /// Why this viewer cannot approve now. `charge` is what the approval would deduct; `alone`,
    /// that nobody else can decide leave, so their own waits for them.
    pub(super) fn refusal(&self, charge: Option<i64>, alone: bool) -> Option<&'static str> {
        if self.status != "pending" || !self.in_scope {
            None
        } else if self.own() && !alone {
            Some("leave_decide_requester_forbidden")
        } else if !self.bound {
            Some("leave.refuse.identity_unbound")
        } else if self.period_closed {
            Some("leave_period_closed")
        } else if self.resolved_by_viewer {
            Some("leave_decide_resolver_forbidden")
        } else if charge.is_none() {
            Some("leave_calendar_review_required")
        } else if charge == Some(0) {
            Some("leave_no_scheduled_workdays")
        } else if self.remaining_micros.is_none() {
            Some("leave_balance_unknown")
        } else if self.over_balance(charge) {
            Some("leave_balance_insufficient")
        } else {
            None
        }
    }

    pub(super) fn document(&self, label: &str, charge: Option<i64>) -> Value {
        let status = match self.status.as_str() {
            "pending" => "IN_APPROVAL",
            "approved" => "APPROVED",
            "time_change_consult" => "TIME_CHANGE",
            "returned" => "RETURNED",
            "withdrawn" => "CANCELLED",
            _ => "REJECTED",
        };
        json!({
            "id": format!("{PREFIX}{}", self.id),
            "box": if self.box_name.is_empty() { "completed" } else { &self.box_name },
            "title": self.name,
            "summary": self.decision_comment.as_deref().unwrap_or_default(),
            "document_no": self.document_no,
            "decision_refusal": self.refusal(charge, false),
            "source": { "key": "leave", "label": label },
            "status": { "key": status },
            "requester": { "id": self.requester_user_id, "name": self.name },
            "requested_at": rfc3339(self.created_at),
            "revision": self.request_version,
            "step_up_required": false,
            "facts": [],
            "route": [{
                "id": self.id,
                "role_key": "leave_approve",
                "step_kind": "APPROVE",
                "assignee": self.decided_by_name.as_deref().unwrap_or_default(),
                // Nobody decided what was withdrawn.
                "state": match status { "IN_APPROVAL" => "current", "CANCELLED" => "waiting", _ => "done" },
                "decision": if status == "IN_APPROVAL" { "PENDING" } else { status },
                "decided_at": self.decided_at.map(rfc3339),
            }],
            "viewer": { "kind": "employee", "id": self.subject_employee_id },
            "leave": {
                "leave_type": self.leave_type,
                "partial_day_period": self.partial_day_period,
                "start_date": self.start_date.to_string(),
                "end_date": self.end_date.to_string(),
                "workplace": self.workplace,
                "unit": self.unit.as_ref().filter(|_| self.current()),
                "charge_units": charge.map(days),
                "remaining_units": self.remaining_micros.filter(|_| self.current()).map(days),
                "remaining_after_units": self.remaining_after(charge),
                "unit_headcount": self.unit_headcount.filter(|_| self.current()),
                "others_away": self.others_away.filter(|_| self.current()),
                "other_days": self.other_days,
                "moved_from": self.moved_from,
                "moved_to": self.moved_to.as_ref().filter(|_| self.current()),
            },
        })
    }

    fn remaining_after(&self, charge: Option<i64>) -> Option<String> {
        // Once approved the balance has already moved.
        (self.status == "pending")
            .then(|| Some(days(self.remaining_micros? - charge?)))
            .flatten()
    }
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// Millionths of a leave day as the exact decimal the leave API sends.
pub(super) fn days(micros: i64) -> String {
    let (sign, micros) = (if micros < 0 { "-" } else { "" }, micros.unsigned_abs());
    format!("{sign}{}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

/// What the days of each request cost now, where the viewer may decide it and nobody set its charge
/// by hand: the schedule or a holiday may have changed since it was filed.
pub(super) async fn current_charges(
    tx: &mut Tx<'_>,
    p: &Principal,
    rows: &[LeaveRow],
) -> Result<Vec<Option<CurrentCharge>>, KernelError> {
    let computed = |row: &LeaveRow| row.status == "pending" && row.in_scope && !row.charge_by_hand;
    let queries = rows
        .iter()
        .filter(|row| computed(row))
        .map(|row| charge_query(p, row))
        .collect::<Result<Vec<_>, _>>()?;
    let mut now = current_charges_in_tx(tx, &queries).await?.into_iter();
    Ok(rows
        .iter()
        .map(|row| computed(row).then(|| now.next()).flatten())
        .collect())
}

pub(super) async fn page(
    tx: &mut Tx<'_>,
    p: &Principal,
    q: &ListQuery,
    after: Option<(OffsetDateTime, Uuid)>,
) -> Result<SourcePage, KernelError> {
    let label = source_catalog()?.leave.ko;
    let mut page = SourcePage::empty("leave", label.clone());
    if q.source.as_deref().is_some_and(|source| source != "leave") {
        return Ok(page);
    }
    let scope = DecisionScope::load(tx, p.org_id, p.user_id)
        .await
        .map_err(db)?;
    let found = counts(tx, p, &scope, q.q.as_deref()).await.map_err(db)?;
    for (name, count) in &mut page.box_counts {
        *count = found
            .get(*name)
            .map_or(0, |n| usize::try_from(*n).unwrap_or(0));
    }
    page.in_box_count = page
        .box_counts
        .get(q.box_name.as_str())
        .copied()
        .unwrap_or(0);
    let mut filter = Filter {
        box_name: &q.box_name,
        search: q.q.as_deref(),
        after,
        limit: i64::try_from(q.limit.unwrap_or(50) + 1).unwrap_or(i64::MAX),
        id: None,
    };
    let (actor, org) = (p.user_id.to_string(), p.org_id.to_string());
    let admitted = |row: &LeaveRow| {
        approval_document_list::decide(&actor, &org, &org, row.facts(), &q.box_name).map_err(db)
    };
    if page.in_box_count > 0 {
        let found = rows(tx, p, &scope, &filter).await.map_err(db)?;
        let now = current_charges(tx, p, &found).await?;
        for (row, now) in found.iter().zip(&now) {
            if admitted(row)? {
                page.items.push(ProjectedItem {
                    sort_at: row.sort_at,
                    sort_id: row.id,
                    document: row.document(&label, row.charge(now.as_ref())),
                });
            }
        }
    }
    if let Some(id) = q.focus.as_deref().and_then(key) {
        (filter.id, filter.after) = (Some(id), None);
        let found = rows(tx, p, &scope, &filter).await.map_err(db)?;
        if let Some(row) = found.first()
            && row.box_name == q.box_name
            && admitted(row)?
        {
            let now = current_charges(tx, p, &found).await?;
            let charge = row.charge(now.first().and_then(Option::as_ref));
            page.focused = Some(row.document(&label, charge));
        }
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    #[test]
    fn leave_days_are_written_exactly() {
        assert_eq!(super::days(500_000), "0.500000");
        assert_eq!(super::days(12_500_000), "12.500000");
        assert_eq!(super::days(-1_500_000), "-1.500000");
    }
}
