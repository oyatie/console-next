// SPDX-License-Identifier: LicenseRef-Proprietary
//! What data health says of a salary account that is on file but not paid as it stands.
use super::*;

/// Money goes where the code says, not the name: a pair that does not fit waits for whoever may edit it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_whose_bank_and_code_disagree_is_due_at_the_payday_and_stays_as_it_is(
    pool: PgPool,
) {
    let w = managed(&pool).await;
    let (org, person, on) = (w.tenant.org, w.employee, today_kst() + Duration::days(9));
    let payday = NextPayday {
        employee_id: person,
        pay_group: "Office".into(),
        month: today_kst().replace_day(1).unwrap(),
        cutoff_on: None,
        pay_on: on,
        has_wage: true,
    };
    let hr = w
        .tenant
        .hr
        .clone()
        .with_next_paydays(Arc::new(Paydays(vec![payday])));
    seed_bank_account(&pool, org, person, *w.user.as_uuid(), true).await;
    for (bank, waits) in [
        // A name on no list says nothing against the code.
        ("'088', 'Synthetic Bank'", false),
        ("'088', 'IBK'", true),
        ("'301', 'IBK'", true),
        ("'003', 'ibk'", false),
        // Two banks carry this name; the code says which.
        ("'011', 'NH'", false),
    ] {
        let set = format!(
            "UPDATE employee_bank_accounts SET (bank_code, bank_name) = ({bank}) WHERE org_id = $1 AND employee_id = $2"
        );
        sql(&pool, &set, org, person).await;
        let work = read(&w, &hr, serde_json::json!({})).await;
        let expected = waits.then(|| (Step::Payday, Some(on.to_string())));
        assert_eq!(
            due(&work, "bank_account_check"),
            Vec::from_iter(expected),
            "{bank}"
        );
        assert_eq!(due(&work, "bank_account_missing"), []);
    }
}
