// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use super::*;

fn sample(field: &str, before: Option<Value>, after: Value) -> EmployeeCorrectionItem {
    EmployeeCorrectionItem {
        id: Uuid::nil(),
        employee_id: Uuid::nil(),
        field: field.into(),
        before,
        after,
        reason_code: "CORRECTION".into(),
        note: Some("internal note".into()),
        actor_id: Uuid::nil(),
        actor_name: Some("HR".into()),
        change_request_id: None,
        review_required: false,
        batch_id: None,
        import_run_id: None,
        recorded_at: OffsetDateTime::UNIX_EPOCH,
    }
}

#[test]
fn cursor_round_trips_and_clamps_limits() {
    let at = OffsetDateTime::from_unix_timestamp_nanos(1_790_000_000_555_000_000).unwrap();
    let id = Uuid::from_u128(42);
    let q = EmployeeCorrectionsQuery {
        limit: Some(999),
        cursor: Some(encode_corrections_cursor(at, id)),
    };
    let (limit, before) = parse_page(&q).unwrap();
    assert_eq!(limit, MAX_CORRECTIONS_PAGE);
    assert_eq!(before, Some((at, id)));

    let bad = EmployeeCorrectionsQuery {
        limit: None,
        cursor: Some("malformed".into()),
    };
    assert!(parse_page(&bad).is_err());
}

#[test]
fn read_only_directory_reader_sees_only_directory_allow_list() {
    let read_only = CorrectionsReadAccess {
        person_manage: false,
        org_wide_manage: false,
        pay: true,
        own: false,
    };
    for field in [
        "sex",
        "address",
        "careers",
        "exit_reason",
        "register_note",
        "name_hanja",
        "name_en",
        "nationality",
        "photo",
        "personal_email",
        "emergency_contacts",
        "group_service_start_date",
        "bank_account_registered",
        "base_pay",
        "pay_unit",
        "phone",
        "birth_date",
        "id_type",
        "probation_end_date",
        "unknown_future_field",
    ] {
        let out = project_for_access(
            sample(field, Some(json!("old-secret")), json!("new-secret")),
            read_only,
        );
        assert_eq!(out.before, Some(json!(null)), "{field} before");
        assert_eq!(out.after, json!(null), "{field} after");
        assert_eq!(out.note, None, "{field} note");
    }

    for field in ["name", "employee_number", "job", "work_email", "grade_id"] {
        let out = project_for_access(sample(field, Some(json!("Old")), json!("New")), read_only);
        assert_eq!(out.before, Some(json!("Old")), "{field} before");
        assert_eq!(out.after, json!("New"), "{field} after");
        assert_eq!(out.note.as_deref(), Some("internal note"), "{field} note");
    }
}

#[test]
fn person_scoped_manager_cannot_see_org_wide_register_fields_or_unmasked_reveals() {
    let scoped = CorrectionsReadAccess {
        person_manage: true,
        org_wide_manage: false,
        pay: true,
        own: false,
    };
    for field in [
        "sex",
        "address",
        "careers",
        "exit_reason",
        "register_note",
        "future_field",
    ] {
        let out = project_for_access(
            sample(field, Some(json!("old-reg")), json!("new-reg")),
            scoped,
        );
        assert_eq!(out.before, Some(json!(null)), "{field} before");
        assert_eq!(out.after, json!(null), "{field} after");
        assert_eq!(out.note, None, "{field} note");
    }

    for field in ["name_hanja", "name_en", "nationality", "photo", "base_pay"] {
        let out = project_for_access(sample(field, Some(json!("Old")), json!("New")), scoped);
        assert_eq!(out.before, Some(json!("Old")), "{field} before");
        assert_eq!(out.after, json!("New"), "{field} after");
    }

    let phone = project_for_access(
        sample(
            "phone",
            Some(json!("+821012345678")),
            json!("+821098765432"),
        ),
        scoped,
    );
    assert_eq!(phone.before, Some(json!("010-••••-5678")));
    assert_eq!(phone.after, json!("010-••••-5432"));

    let email = project_for_access(
        sample(
            "personal_email",
            Some(json!("a@example.com")),
            json!("b@example.com"),
        ),
        scoped,
    );
    assert_eq!(email.before, Some(json!("••••")));
    assert_eq!(email.after, json!("••••"));
}

#[test]
fn org_wide_manager_sees_register_fields_with_address_masked_and_fails_closed_on_unknown() {
    let org_wide = CorrectionsReadAccess {
        person_manage: true,
        org_wide_manage: true,
        pay: false,
        own: false,
    };
    for field in ["sex", "careers", "exit_reason", "register_note"] {
        let out = project_for_access(sample(field, Some(json!("Old")), json!("New")), org_wide);
        assert_eq!(out.before, Some(json!("Old")), "{field} before");
        assert_eq!(out.after, json!("New"), "{field} after");
    }
    let own = CorrectionsReadAccess {
        own: true,
        ..org_wide
    };
    let reason = sample("exit_reason", Some(json!("Old")), json!("New"));
    let reason = project_for_access(reason, own);
    assert_eq!(
        (reason.before, reason.after),
        (Some(json!(null)), json!(null))
    );

    let addr = project_for_access(
        sample("address", Some(json!({"road": "1"})), json!({"road": "2"})),
        org_wide,
    );
    assert_eq!(addr.before, Some(json!("••••")));
    assert_eq!(addr.after, json!("••••"));

    for field in ["base_pay", "pay_unit"] {
        let out = project_for_access(sample(field, Some(json!("Old")), json!("New")), org_wide);
        assert_eq!(
            out.before,
            Some(json!(null)),
            "{field} needs the payroll right"
        );
        assert_eq!(out.after, json!(null), "{field} needs the payroll right");
        assert_eq!(out.note, None, "{field} note");
    }

    let unknown = project_for_access(
        sample("unlisted_field", Some(json!("Old")), json!("New")),
        org_wide,
    );
    assert_eq!(unknown.before, Some(json!(null)));
    assert_eq!(unknown.after, json!(null));
    assert_eq!(unknown.note, None);
}
