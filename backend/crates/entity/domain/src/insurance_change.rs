//! A dated change to a workplace's relations with the four social insurances
//! (the insurance PUT): only the insurers listed change, and of each only what its row names;
//! the whole row is then validated as on creation.

use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::{Map, Value};

use crate::codes::Insurer;
use crate::insurance::{InsuranceDraft, InsurerInput, validate_insurer};
use crate::refusal::{Issues, NOT_APPLICABLE, REQUIRED, Refusal};

/// One insurer's row of a change, as the request names it: a field it leaves out stays on record,
/// an explicit null clears it.
#[derive(Debug, Clone, Serialize)]
#[serde(transparent)]
pub struct InsurerChange(Map<String, Value>);

impl<'de> Deserialize<'de> for InsurerChange {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let named = Map::deserialize(d)?;
        InsurerInput::deserialize(Value::Object(named.clone())).map_err(D::Error::custom)?;
        Ok(Self(named))
    }
}

/// What hangs on another field is given with it: the main workplace belongs to the unit, the label
/// and year to the business type, the term to the form. A row that names a new value of the first
/// does not take the old one's rest over.
const HANGS: [(&str, &[&str]); 3] = [
    ("unit_mode", &["main_workplace_id"]),
    (
        "iaci_business_type_code",
        &["iaci_business_type_label", "iaci_insurance_year"],
    ),
    ("iaci_business_form", &["iaci_term_from", "iaci_term_to"]),
];

/// What a status says there is not: no number yet, or no insurance at all.
fn denied_by(status: Option<&str>) -> &'static [&'static str] {
    match status {
        Some("ESTABLISHED_NUMBER_PENDING") => &["mgmt_no"],
        Some("NOT_ESTABLISHED") => &["mgmt_no", "established_on"],
        _ => &[],
    }
}

impl InsurerChange {
    /// The insurer whose row this changes; `None` when it names none, or one there is not.
    #[must_use]
    pub fn insurer(&self) -> Option<Insurer> {
        Insurer::parse(self.0.get("insurer")?.as_str()?)
    }

    /// The main workplace the row names.
    #[must_use]
    pub fn main_workplace(&self) -> Option<uuid::Uuid> {
        self.0.get("main_workplace_id")?.as_str()?.parse().ok()
    }

    /// The whole row this change leaves from `from` on. `before` is the insurer's row in force
    /// that day, its columns by name. A relation started again on a later day than its end is a
    /// new one, so it takes nothing over; an end taken back on its own day never was one.
    ///
    /// # Errors
    /// A stored column whose type is no longer the field's.
    pub fn over(
        &self,
        before: Option<&Map<String, Value>>,
        from: time::Date,
    ) -> Result<InsurerInput, serde_json::Error> {
        let ended = |row: &Map<String, Value>| row.get("status") == Some(&"ENDED".into());
        let mut row = before.cloned().unwrap_or_default();
        let from = from.to_string();
        let past = row.get("effective_from").and_then(Value::as_str) < Some(from.as_str());
        if ended(&row) && past && self.0.contains_key("status") && !ended(&self.0) {
            row.clear();
        }
        let status = self.0.get("status").and_then(Value::as_str);
        for (field, hanging) in HANGS.into_iter().chain([("status", denied_by(status))]) {
            let on_file = row.get(field).unwrap_or(&Value::Null);
            if self.0.get(field).is_some_and(|named| named != on_file) {
                row.retain(|name, _| !hanging.contains(&name.as_str()));
            }
        }
        row.extend(self.0.clone());
        serde_json::from_value(Value::Object(row))
    }
}

/// # Errors
/// 422: no insurer listed, an unknown or repeated insurer, a relation that
/// points at the workplace itself, or any field issue of one insurer.
pub fn validate_insurance_change(
    workplace: uuid::Uuid,
    insurers: &[InsurerInput],
) -> Result<Vec<InsuranceDraft>, Refusal> {
    let mut is = Issues::default();
    if insurers.is_empty() {
        is.push("insurers", REQUIRED);
    }
    let mut seen = Vec::new();
    let mut drafts = Vec::new();
    for (idx, input) in insurers.iter().enumerate() {
        let field = format!("insurers[{idx}]");
        let Some(insurer) = is.choice(
            &format!("{field}.insurer"),
            input.insurer.as_deref(),
            true,
            Insurer::parse,
        ) else {
            continue;
        };
        if seen.contains(&insurer) {
            is.push(format!("{field}.insurer"), "duplicate");
            continue;
        }
        seen.push(insurer);
        if input.main_workplace_id == Some(workplace) {
            is.push(format!("{field}.main_workplace_id"), NOT_APPLICABLE);
        }
        if let Some(d) = validate_insurer(&mut is, &field, input, insurer, None) {
            drafts.push(d);
        }
    }
    is.finish(|| drafts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn nps(status: &str) -> InsurerInput {
        InsurerInput {
            insurer: Some("NPS".into()),
            status: Some(status.into()),
            ..InsurerInput::default()
        }
    }

    #[test]
    fn only_listed_insurers_change_and_each_is_validated() {
        let me = uuid::Uuid::new_v4();
        let ok = validate_insurance_change(me, &[nps("NOT_ESTABLISHED")]).unwrap();
        assert_eq!((ok.len(), ok[0].insurer), (1, Insurer::Nps));
        let fields = |r: Result<Vec<InsuranceDraft>, Refusal>| {
            r.unwrap_err()
                .fields
                .into_iter()
                .map(|f| (f.field, f.code))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            fields(validate_insurance_change(me, &[])),
            vec![("insurers".to_owned(), "required")]
        );
        assert_eq!(
            fields(validate_insurance_change(
                me,
                &[nps("NOT_ESTABLISHED"), nps("NOT_ESTABLISHED")]
            )),
            vec![("insurers[1].insurer".to_owned(), "duplicate")]
        );
        // ESTABLISHED needs its management number and establishment date.
        let missing = fields(validate_insurance_change(me, &[nps("ESTABLISHED")]));
        assert!(
            missing
                .iter()
                .any(|(f, c)| f == "insurers[0].mgmt_no" && *c == "required"),
            "{missing:?}"
        );
        let selfref = InsurerInput {
            unit_mode: Some("PART_OF".into()),
            main_workplace_id: Some(me),
            ..nps("NOT_ESTABLISHED")
        };
        assert!(
            fields(validate_insurance_change(me, &[selfref]))
                .iter()
                .any(|(f, _)| f == "insurers[0].main_workplace_id")
        );
    }

    /// The industrial accident insurance of a workplace insured under another one, as stored.
    fn on_file(status: &str) -> Map<String, Value> {
        let row = json!({
            "insurer": "IACI", "version": 3, "effective_from": "2026-03-02", "status": status,
            "mgmt_no": "12345678901", "established_on": "2020-03-02", "unit_mode": "PART_OF",
            "main_workplace_id": uuid::Uuid::from_u128(7), "iaci_business_type_code": "41001",
            "iaci_business_type_label": "Building works", "iaci_insurance_year": 2026,
            "iaci_business_form": "FIXED_TERM", "iaci_term_from": "2026-01-01",
            "iaci_term_to": "2026-12-31", "prime_contractor_mgmt_no": "98765432109",
        });
        row.as_object().unwrap().clone()
    }

    /// The row a change dated `from` leaves, field by field; what is empty is null.
    fn after(status: &str, from: time::Date, change: Value) -> Map<String, Value> {
        let change: InsurerChange = serde_json::from_value(change).unwrap();
        let row = change.over(Some(&on_file(status)), from).unwrap();
        json!(row).as_object().unwrap().clone()
    }

    #[test]
    fn a_row_keeps_what_it_leaves_out_and_null_clears() {
        let later = time::macros::date!(2026 - 06 - 01);
        let mut expected = on_file("ESTABLISHED");
        expected.retain(|k, _| k != "version" && k != "effective_from");
        expected.insert("mgmt_no".into(), "12345678909".into());
        let mut corrected = after(
            "ESTABLISHED",
            later,
            json!({ "insurer": "IACI", "status": "ESTABLISHED", "mgmt_no": "12345678909" }),
        );
        corrected.retain(|k, v| expected.contains_key(k) || !v.is_null());
        assert_eq!(corrected, expected);

        let cleared = after(
            "ESTABLISHED",
            later,
            json!({ "insurer": "IACI", "prime_contractor_mgmt_no": null }),
        );
        assert!(cleared["prime_contractor_mgmt_no"].is_null());
        assert_eq!(cleared["mgmt_no"], "12345678901");
    }

    #[test]
    fn a_new_value_does_not_take_over_what_hung_on_the_old_one() {
        let later = time::macros::date!(2026 - 06 - 01);
        for (named, value, gone) in [
            ("unit_mode", "OWN", vec!["main_workplace_id"]),
            (
                "status",
                "NOT_ESTABLISHED",
                vec!["mgmt_no", "established_on"],
            ),
            ("status", "ESTABLISHED_NUMBER_PENDING", vec!["mgmt_no"]),
            // What ends keeps its number on record.
            ("status", "ENDED", vec![]),
            (
                "iaci_business_type_code",
                "41002",
                vec!["iaci_business_type_label", "iaci_insurance_year"],
            ),
            (
                "iaci_business_form",
                "CONTINUING",
                vec!["iaci_term_from", "iaci_term_to"],
            ),
        ] {
            let row = after(
                "ESTABLISHED",
                later,
                json!({ "insurer": "IACI", named: value }),
            );
            for (field, before) in on_file("ESTABLISHED") {
                if field == named || !row.contains_key(&field) {
                    continue;
                }
                let kept = if gone.contains(&field.as_str()) {
                    Value::Null
                } else {
                    before
                };
                assert_eq!(row[&field], kept, "{named}: {field}");
            }
        }
    }

    #[test]
    fn a_relation_started_again_takes_nothing_over_and_an_end_taken_back_keeps_all() {
        let again = json!({ "insurer": "IACI", "status": "ESTABLISHED" });
        let later = after("ENDED", time::macros::date!(2026 - 06 - 01), again.clone());
        let named: Vec<_> = later
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, _)| k)
            .collect();
        assert_eq!(named, ["insurer", "status"]);
        let same_day = after("ENDED", time::macros::date!(2026 - 03 - 02), again);
        for field in ["mgmt_no", "main_workplace_id", "prime_contractor_mgmt_no"] {
            assert_eq!(same_day[field], on_file("ENDED")[field]);
        }
    }
}
