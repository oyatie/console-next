// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person is paid leaves a kept answer only for somebody who may read it now.
use super::outcome::ReadFuture;
use console_platform_authz::Principal;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Whether the reader may read the pay of every one of these people now.
#[derive(Clone, Copy)]
pub struct PayReader(pub for<'a> fn(&'a PgPool, &'a Principal, Vec<Uuid>) -> ReadFuture<'a>);

impl PayReader {
    /// The one the application put on the route, if any.
    pub(crate) fn of(request: &axum::extract::Request) -> Option<Self> {
        request.extensions().get().copied()
    }
}

/// `wage` is what a certificate states, amount and unit in one.
const AMOUNTS: [&str; 5] = ["wage_won", "pay_unit", "base_pay", "base_pay_won", "wage"];

/// Takes the pay out of `result` unless `reader` allows the people the command wrote to, or wrote about.
/// shortcut: one of them whose pay is closed closes everybody's in that answer; ask per object once a
/// kept answer lists several people with their pay.
pub(super) async fn mask(
    pool: &PgPool,
    p: &Principal,
    touched: &Value,
    reader: Option<PayReader>,
    result: &mut Value,
) {
    if !states_pay(result) {
        return;
    }
    let open = match (reader, about(touched, result)) {
        (Some(PayReader(may_read)), Some(people)) => may_read(pool, p, people).await,
        _ => false,
    };
    if !open {
        take_out(result);
    }
}

/// The people an answer names a pay of: those written to, the one it is about, and one for each line of a
/// payroll run. `None` where a pay belongs to nobody known.
fn about(touched: &Value, result: &Value) -> Option<Vec<Uuid>> {
    let id = |value: &Value| Uuid::parse_str(value.as_str()?).ok();
    let mut people: Vec<Uuid> = (touched.as_array().into_iter().flatten())
        .filter(|item| item["type"] == "employee")
        .map(|item| &item["id"])
        .chain(result.get("employee_id"))
        .filter_map(id)
        .collect();
    let lines = result["lines"].as_array().into_iter().flatten();
    for line in lines.filter(|line| states_pay(line)) {
        people.push(id(&line["employee_id"])?);
    }
    (!people.is_empty()).then_some(people)
}

fn stated(fields: &Map<String, Value>) -> bool {
    AMOUNTS
        .iter()
        .any(|key| fields.get(*key).is_some_and(|value| !value.is_null()))
}

fn states_pay(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(states_pay),
        Value::Object(fields) => stated(fields) || fields.values().any(states_pay),
        _ => false,
    }
}

fn take_out(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(take_out),
        Value::Object(fields) => {
            if fields.get("payload").is_some_and(states_pay) {
                // A request for another pay: its notes may name the amount, and what was asked for stays named.
                for note in ["note", "decision_note"] {
                    if let Some(text) = fields.get_mut(note) {
                        *text = Value::Null;
                    }
                }
                let changes = fields
                    .get_mut("payload")
                    .and_then(|payload| payload.get_mut("changes"))
                    .and_then(Value::as_object_mut);
                for (_, asked) in (changes.into_iter().flatten())
                    .filter(|(field, _)| AMOUNTS.contains(&field.as_str()))
                {
                    *asked = Value::Null;
                }
            }
            if stated(fields) {
                for key in AMOUNTS {
                    fields.remove(key);
                }
                fields.insert("pay_withheld".into(), json!(true));
            }
            fields.values_mut().for_each(take_out);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_answer_loses_every_amount_and_nothing_else() {
        let request = json!({ "id": "r", "note": "from 3100000 to 3300000", "decision_note": "3300000 is right",
            "payload": { "changes": { "base_pay": "3300000", "job": "Settlement" } } });
        let mut kept = json!({
            "employment": { "base_pay": "3100000.00", "base_pay_won": 3_100_000, "pay_unit": "MONTHLY", "phone": "masked" },
            "items": [{ "wage_won": 3_100_000, "pay_unit": "MONTHLY", "weekly_minutes": 2400 }, request],
            "snapshot": { "wage": { "won": "3100000", "unit": "MONTHLY" }, "name": "Employee one" },
        });
        assert!(states_pay(&kept));
        take_out(&mut kept);
        assert!(!states_pay(&kept), "{kept}");
        assert_eq!(
            kept,
            json!({
                "employment": { "phone": "masked", "pay_withheld": true },
                "items": [
                    { "weekly_minutes": 2400, "pay_withheld": true },
                    { "id": "r", "note": null, "decision_note": null,
                      "payload": { "changes": { "base_pay": null, "job": "Settlement" } } },
                ],
                "snapshot": { "name": "Employee one", "pay_withheld": true },
            })
        );
    }

    #[test]
    fn the_lines_of_a_payroll_run_say_whose_pay_they_state() {
        let [one, two] = [1, 2].map(Uuid::from_u128);
        let run = json!([{ "type": "payroll_run", "id": Uuid::from_u128(9) }]);
        let line = |who: Option<Uuid>, won: Option<i64>| json!({ "employee_id": who, "base_pay_won": won });
        let lines = |lines: &[Value]| about(&run, &json!({ "lines": lines }));
        let first = line(Some(one), Some(3_100_000));
        let second = line(Some(two), Some(2_900_000));
        assert_eq!(lines(&[first.clone(), second]), Some(vec![one, two]));
        assert_eq!(
            lines(&[first.clone(), line(None, None)]),
            Some(vec![one]),
            "a line without a pay"
        );
        assert_eq!(lines(&[first, line(None, Some(2_900_000))]), None, "whose?");
        assert_eq!(lines(&[]), None);
    }

    #[test]
    fn an_answer_without_a_pay_is_left_alone() {
        let kept = json!({ "note": "moved", "payload": { "changes": { "job": "Settlement", "base_pay": null } } });
        assert!(!states_pay(&kept));
    }
}
