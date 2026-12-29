use super::*;

#[test]
fn allows_each_documented_transition() {
    use OrgChangeStatus as S;
    for (from, to) in [
        // The shipped submit path: preflight persists nothing.
        (S::Draft, S::InApproval),
        (S::Prechecked, S::Draft),
        (S::Prechecked, S::InApproval),
        // approval.policy.org_structure = none (decisions #26).
        (S::Draft, S::Approved),
        (S::Prechecked, S::Approved),
        (S::InApproval, S::Approved),
        (S::InApproval, S::Rejected),
        (S::InApproval, S::Returned),
        (S::InApproval, S::Cancelled),
        (S::Returned, S::Draft),
        (S::Returned, S::InApproval),
        (S::Returned, S::Approved),
        (S::Returned, S::Cancelled),
        (S::Approved, S::Applied),
        // A legacy SETTLING abolition still archives (org-05: none opens now).
        (S::Settling, S::Archived),
        (S::Draft, S::Cancelled),
        (S::Prechecked, S::Cancelled),
        // org-02: a scheduled (APPROVED, not yet applied) change is cancelled.
        (S::Approved, S::Cancelled),
    ] {
        from.can_transition_to(to).expect("documented transition");
    }
}

#[test]
fn rejects_illegal_terminal_and_skip_transitions() {
    use OrgChangeStatus as S;
    for (from, to) in [
        // Preflight persists nothing: no caller may promote a DRAFT to
        // PRECHECKED. Re-introducing the write fails here, with no database.
        (S::Draft, S::Prechecked),
        (S::Approved, S::Archived),
        (S::Applied, S::Draft),
        (S::Archived, S::Settling),
        (S::Rejected, S::InApproval),
        (S::Cancelled, S::Draft),
        (S::Settling, S::Applied),
        // org-05: an applied abolition never opens a tick list again.
        (S::Approved, S::Settling),
    ] {
        assert!(from.can_transition_to(to).is_err(), "{from:?} -> {to:?}");
    }
}

#[test]
fn status_round_trips_through_db_vocabulary() {
    use OrgChangeStatus as S;
    for status in [
        S::Draft,
        S::Prechecked,
        S::InApproval,
        S::Returned,
        S::Approved,
        S::Applied,
        S::Settling,
        S::Archived,
        S::Rejected,
        S::Cancelled,
    ] {
        assert_eq!(S::from_db(status.as_db()).unwrap(), status);
    }
    assert!(S::from_db("BOGUS").is_err());
}

#[test]
fn terminal_statuses_are_exactly_the_four_documented_ones() {
    use OrgChangeStatus as S;
    let terminal: Vec<S> = [
        S::Draft,
        S::Prechecked,
        S::InApproval,
        S::Returned,
        S::Approved,
        S::Applied,
        S::Settling,
        S::Archived,
        S::Rejected,
        S::Cancelled,
    ]
    .into_iter()
    .filter(|s| s.is_terminal())
    .collect();
    assert_eq!(
        terminal,
        vec![S::Applied, S::Archived, S::Rejected, S::Cancelled]
    );
}

#[test]
fn summary_serializes_its_date_as_iso_and_conceals_every_name() {
    let mut summary = OrgChangeSummary {
        id: Uuid::nil(),
        command_id: None,
        code: "OC-2026-0001".into(),
        kind: OrgChangeKind::Reorg,
        status: OrgChangeStatus::Draft,
        refused: false,
        target: OrgChangeTarget {
            kind: TargetKind::Region,
            target_ref: Uuid::nil().to_string(),
            label: "수도권".into(),
        },
        effective_date: Date::from_calendar_date(2026, time::Month::July, 24).unwrap(),
        applies_at: None,
        created_unit_ids: None,
        reason: "개편".into(),
        headcount: 0,
        site_count: 0,
        team_count: 0,
        drafted_by: Uuid::nil(),
        drafted_by_name: Some("Drafter".into()),
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
        supersedes_id: None,
        waiting_on: Some(WaitingStep {
            role_key: "named_user".into(),
            assigned_user_name: Some("Approver".into()),
            assigned_delegate_name: Some("Delegate".into()),
            due_at: None,
        }),
    };
    let json = serde_json::to_value(&summary).unwrap();
    // Without this pin the workspace `time` build (no serde-human-readable)
    // would emit `[2026, 205]` and break every generated client.
    assert_eq!(json["effectiveDate"], "2026-07-24");

    summary.conceal_names();
    let json = serde_json::to_value(&summary).unwrap();
    assert_eq!(json["draftedByName"], serde_json::Value::Null);
    assert_eq!(
        json["waitingOn"],
        serde_json::json!({"roleKey": "named_user"})
    );
}

#[test]
fn approval_chain_order_and_settlement_catalog_are_fixed() {
    assert_eq!(
        ApprovalRoleKey::ORDER.map(ApprovalRoleKey::as_db),
        ["hr", "finance", "legal", "executive"]
    );
    assert_eq!(SettlementKey::ALL.len(), 6);
    for key in SettlementKey::ALL {
        assert!(!key.label().is_empty());
        assert_eq!(
            serde_json::to_value(key).unwrap(),
            serde_json::Value::String(key.as_db().to_owned())
        );
    }
}

#[test]
fn returned_status_is_editable_non_terminal_and_resubmittable() {
    use OrgChangeStatus as S;
    assert!(!S::Returned.is_terminal());
    assert!(S::Returned.is_draft_editable());
    assert!(S::Draft.is_draft_editable());
    assert!(S::Prechecked.is_draft_editable());
    assert!(!S::InApproval.is_draft_editable());
    assert!(!S::Rejected.is_draft_editable());
    assert_eq!(
        StepDecision::from_db("RETURNED").unwrap(),
        StepDecision::Returned
    );
    assert_eq!(StepDecision::Returned.as_db(), "RETURNED");
    assert!(S::Returned.can_transition_to(S::Applied).is_err());
    assert!(S::Returned.can_transition_to(S::Rejected).is_err());
    assert!(S::Draft.can_transition_to(S::Returned).is_err());
    let ret_cmd = StepDecisionCommand {
        approved: false,
        returned: true,
        ..Default::default()
    };
    assert_eq!(ret_cmd.effective_decision(), StepDecision::Returned);
    let approve_cmd = StepDecisionCommand {
        approved: true,
        ..Default::default()
    };
    assert_eq!(approve_cmd.effective_decision(), StepDecision::Approved);
    let reject_cmd = StepDecisionCommand::default();
    assert_eq!(reject_cmd.effective_decision(), StepDecision::Rejected);
}
