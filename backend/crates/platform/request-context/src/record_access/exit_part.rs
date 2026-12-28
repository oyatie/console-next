// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a kept answer about somebody's exit still shows its reader, by the rights held now.
use console_platform_authz::access::NodeKind;
use console_platform_authz::access::exit::{
    ExitPart, NOTICE_READERS, REASON_READERS, WORDS_READERS,
};
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_authz::{Feature, Principal};
use console_platform_db::DbError;
use serde_json::{Map, Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::hr::at_branch;

/// By default nothing.
#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub figures: bool,
    pub part: ExitPart,
}

impl Seen {
    pub(super) fn mask_case(self, fields: &mut Map<String, Value>) {
        let part = self.part;
        if !part.words {
            fields.remove("closed_reason");
            fields.insert("site_manager_note".into(), json!(""));
        }
        if !part.reason {
            fields.remove("exit_reason_code");
            for derived in ["involuntary", "notice_required"] {
                fields.insert(derived.into(), Value::Bool(false));
            }
            for name in [
                "reported_by_name",
                "hr_confirmed_by_name",
                "hq_confirmed_by_name",
                "approval_submitted_by_name",
                "closed_by_name",
            ] {
                fields.insert(name.into(), Value::Null);
            }
            fields.insert("reason_withheld".into(), Value::Bool(true));
        }
        if !part.notice {
            for told in ["dismissal_notice", "notice_disposition", "notice_pay"] {
                fields.insert(told.into(), Value::Null);
            }
            fields.insert("protected_periods".into(), json!([]));
        }
        if self.figures {
            return;
        }
        if let Some(Value::Object(pay)) = fields.get_mut("notice_pay") {
            pay.insert("amount_won".into(), Value::Null);
            pay.insert("unavailable_reason".into(), json!("figures_withheld"));
        }
        if let Some(Value::Object(package)) = fields.get_mut("settlement_package") {
            withhold_figures(package);
        }
    }

    pub(super) fn mask_event(self, fields: &mut Map<String, Value>) {
        if !self.part.words {
            fields.insert("comment".into(), json!(""));
        }
        if !self.part.reason {
            for key in [
                "reason_code",
                "comment_code",
                "failure_code",
                "failure_reason",
            ] {
                fields.remove(key);
            }
            fields.insert("reason_withheld".into(), Value::Bool(true));
        }
    }
}

fn withhold_figures(package: &mut Map<String, Value>) {
    for key in [
        "service_days",
        "average_wage_total_won",
        "average_daily_wage_milliwon",
        "severance_pay_won",
        "monthly_ordinary_wage_won",
        "ordinary_daily_wage_won",
        "statutory_daily_wage_milliwon",
        "daily_wage_basis",
    ] {
        package.remove(key);
    }
    let certified = package.get("certification_status").cloned();
    let marker = json!({ "certification_status": certified.unwrap_or(Value::Null) });
    package.insert("statutory_basis".into(), json!({}));
    package.insert("insurance_loss_payload".into(), marker.clone());
    package.insert("approval_payload".into(), marker);
    package.insert("figures_withheld".into(), Value::Bool(true));
}

#[derive(FromRow)]
struct Person {
    id: Uuid,
    home_branch_id: Option<Uuid>,
    own: bool,
    reason: bool,
    words: bool,
    notice: bool,
    settles: bool,
}

/// By case id and, for the exits of a history, by employee id.
pub(super) async fn seen(
    tx: &mut Transaction<'_, Postgres>,
    p: &Principal,
    cases: Vec<Uuid>,
    mut people: Vec<Uuid>,
) -> Result<BTreeMap<Uuid, Seen>, DbError> {
    let cases: Vec<(Uuid, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT id,branch_id,employee_id FROM employee_exit_cases WHERE org_id=$1 AND id=ANY($2)",
    )
    .bind(p.org_id.as_uuid())
    .bind(cases)
    .fetch_all(tx.as_mut())
    .await?;
    let listed = people.clone();
    people.extend(cases.iter().map(|case| case.2));
    let people: BTreeMap<Uuid, Person> = places(tx, p, people)
        .await?
        .into_iter()
        .map(|person| (person.id, person))
        .collect();
    let mut seen = BTreeMap::new();
    for (id, branch, person) in cases {
        let Some(person) = people.get(&person) else {
            continue;
        };
        // A case stays readable from the place that recorded it after the person's place changes.
        let part = part(person, |feature| at_branch(p, feature, branch));
        let figures =
            part.reason && (person.settles || at_branch(p, Feature::ExitSettlementManage, branch));
        seen.insert(id, Seen { figures, part });
    }
    for person in listed.iter().filter_map(|id| people.get(id)) {
        let part = part(person, |feature| {
            !scoped(p, feature) && at_branch(p, feature, person.home_branch_id)
        });
        seen.insert(
            person.id,
            Seen {
                figures: false,
                part,
            },
        );
    }
    Ok(seen)
}

/// A granted right counts for the people at its scope, and `by_place` for the place of the record.
fn part(person: &Person, by_place: impl Fn(Feature) -> bool) -> ExitPart {
    let by_branch = ExitPart::decide(person.own, by_place);
    ExitPart {
        reason: by_branch.reason || (person.reason && !person.own),
        words: by_branch.words || (person.words && !person.own),
        notice: by_branch.notice || (person.notice && !person.own),
    }
}

fn scoped(p: &Principal, feature: Feature) -> bool {
    p.scopes_for(feature).next().is_some()
}

async fn places(
    tx: &mut Transaction<'_, Postgres>,
    p: &Principal,
    people: Vec<Uuid>,
) -> Result<Vec<Person>, DbError> {
    let undecided = |e: String| DbError::Sqlx(sqlx::Error::Protocol(e));
    let facts = if REASON_READERS.iter().any(|feature| scoped(p, *feature)) {
        let facts = load_facts(tx, p.org_id, *p.user_id.as_uuid()).await;
        Some(facts.map_err(|e| undecided(e.to_string()))?)
    } else {
        None
    };
    let mut query = QueryBuilder::new(
        "SELECT e.id,e.home_branch_id,\
         COALESCE(e.id=u.employee_id OR s.person_id=m.person_id OR s.person_id=u.employee_id,false) AS own",
    );
    for (readers, column) in [
        (&REASON_READERS[..], "reason"),
        (&WORDS_READERS[..], "words"),
        (&NOTICE_READERS[..], "notice"),
    ] {
        query.push(",(FALSE");
        for feature in readers.iter().filter(|feature| scoped(p, **feature)) {
            if let Some(facts) = &facts {
                query.push(" OR ");
                facts
                    .visible_employees(feature.as_str())
                    .map_err(|e| undecided(e.to_string()))?
                    .push(&mut query);
            }
        }
        query.push(") AS ").push(column);
    }
    // Amounts are read from a workplace upwards, never through a department.
    let nodes = |kind| -> Vec<Uuid> {
        p.scopes_for(Feature::ExitSettlementManage)
            .filter(|scope| scope.kind == kind)
            .map(|scope| scope.id)
            .collect()
    };
    query.push(",COALESCE(ea.legal_entity_id=ANY(");
    query.push_bind(nodes(NodeKind::LegalEntity));
    query.push(") OR ea.workplace_id=ANY(");
    query.push_bind(nodes(NodeKind::Workplace));
    query.push("),false) AS settles");
    query.push(
        " FROM employees e \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id=e.org_id AND ea.employee_id=e.id \
         LEFT JOIN employee_person_bindings s ON s.org_id=e.org_id AND s.employee_id=e.id \
         LEFT JOIN users u ON u.org_id=e.org_id AND u.id=",
    );
    query.push_bind(*p.user_id.as_uuid());
    query.push(
        " LEFT JOIN employee_person_bindings m ON m.org_id=u.org_id AND m.employee_id=u.employee_id \
         WHERE e.org_id=",
    );
    query.push_bind(*p.org_id.as_uuid());
    query.push(" AND e.id=ANY(").push_bind(people).push(")");
    Ok(query.build_query_as().fetch_all(tx.as_mut()).await?)
}
