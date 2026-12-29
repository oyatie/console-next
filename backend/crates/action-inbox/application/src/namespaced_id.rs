use crate::ActionInboxSource as S;

pub(super) fn valid_namespaced_id(value: &str) -> bool {
    source_of(value).is_some()
        && value
            .split_once(':')
            .is_some_and(|(_, id)| uuid::Uuid::parse_str(id).is_ok())
}

/// The source that issues ids in this id's namespace (the text before `:`).
/// One list serves cursors and attribution, so a new namespace names its source.
pub(super) fn source_of(value: &str) -> Option<S> {
    let (kind, _) = value.split_once(':')?;
    if let Some((filing, insurer)) = kind
        .strip_prefix("insurance_filing_")
        .and_then(|k| k.rsplit_once('_'))
    {
        return (matches!(
            filing,
            "ACQUIRE"
                | "LOSE"
                | "LEAVE"
                | "RESUME"
                | "AGE60"
                | "WORK_CONFIRMATION"
                | "SEPARATION_CERTIFICATE"
                | "ACQUIRE_REQUESTED"
                | "MONTHLY_REMUNERATION"
        ) && matches!(insurer, "NPS" | "NHIS" | "EI" | "IACI"))
        .then_some(S::HrInsurance);
    }
    Some(match kind {
        "approval" => S::Workflow,
        "dispatch" => S::Dispatch,
        "support" => S::Support,
        "support_access" => S::SupportAccess,
        "privacy_request" => S::PrivacyRequests,
        "account_binding_review" => S::AccountBindingReview,
        "leave" | "leave_other_days" | "leave_waiting" => S::Leave,
        "sole_holder_review" => S::SoleHolderReview,
        "access_move" => S::AccessMoves,
        "setting_planned" => S::PlannedSettings,
        "lost_phone" => S::LostPhone,
        "login_code_failed" => S::LoginCodeFailed,
        "work" => S::WorkOrder,
        "payroll" => S::Payroll,
        "governance" => S::Governance,
        "identifier_correction" => S::EntityCorrections,
        "registration_check" => S::RegistrationChecks,
        "org_change" => S::OrgChange,
        "hr_exit" => S::HrExit,
        "hr_lifecycle" => S::HrLifecycle,
        "hr_request" => S::HrRequests,
        "hr_register" => S::HrRegister,
        "hr_identity" => S::HrIdentity,
        "hr_branch" => S::HrBranch,
        "hr_unplaced" => S::HrUnplaced,
        "hr_contract" => S::HrContract,
        "hr_contract_pay" => S::HrContractPay,
        "hr_residence" => S::HrResidence,
        "period_unlock" => S::PeriodUnlock,
        "todo_assigned" => S::TodoAssigned,
        "todo_requested" => S::TodoRequested,
        "grant_notice" | "account_security" | "ops_handover" | "former_job_roles" => S::GrantNotice,
        "setup_entity" | "setup_workplace" | "setup_org" | "setup_approval" | "setup_people"
        | "setup_passkey" | "setup_employees" | "setup_logins" | "setup_roles"
        | "setup_overtime" | "setup_golive" => S::Setup,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::valid_namespaced_id;
    #[test]
    fn filing_cursor_identity_accepts_only_known_kinds_agencies_and_uuid() {
        for kind in ["ACQUIRE", "LOSE", "LEAVE", "RESUME"] {
            for insurer in ["NPS", "NHIS", "EI", "IACI"] {
                assert!(valid_namespaced_id(&format!(
                    "insurance_filing_{kind}_{insurer}:00000000-0000-0000-0000-000000000001"
                )));
            }
        }
        for value in [
            "insurance_filing_ACQUIRE_OTHER:00000000-0000-0000-0000-000000000001",
            "insurance_filing_OTHER_NPS:00000000-0000-0000-0000-000000000001",
            "insurance_filing_ACQUIRE_NPS:not-a-uuid",
            "insurance_filing_ACQUIRE_NPS_extra:00000000-0000-0000-0000-000000000001",
        ] {
            assert!(!valid_namespaced_id(value));
        }
    }

    #[test]
    fn a_decision_a_question_and_a_wait_on_leave_name_one_source() {
        use super::{S, source_of};
        for kind in ["leave", "leave_other_days", "leave_waiting"] {
            let id = format!("{kind}:00000000-0000-0000-0000-000000000001");
            assert_eq!(source_of(&id), Some(S::Leave), "{id}");
        }
    }

    #[test]
    fn each_side_of_a_to_do_request_names_its_own_source() {
        use super::{S, source_of};
        let id = "00000000-0000-0000-0000-000000000001";
        assert_eq!(
            source_of(&format!("todo_assigned:{id}")),
            Some(S::TodoAssigned)
        );
        assert_eq!(
            source_of(&format!("todo_requested:{id}")),
            Some(S::TodoRequested)
        );
        for value in [
            format!("todo:{id}"),
            "todo_assigned:not-a-uuid".to_owned(),
            "todo_requested:".to_owned(),
        ] {
            assert!(!valid_namespaced_id(&value), "{value}");
        }
    }
}

#[cfg(test)]
mod supplementary_cursor_regressions {
    use super::valid_namespaced_id;

    macro_rules! filing_kind {
        ($name:ident, $kind:literal) => {
            #[test]
            fn $name() {
                for insurer in ["NPS", "NHIS", "EI", "IACI"] {
                    let id = format!(
                        "insurance_filing_{}_{}:00000000-0000-0000-0000-000000000001",
                        $kind, insurer
                    );
                    assert!(
                        valid_namespaced_id(&id),
                        "a known filing must continue: {id}"
                    );
                }
            }
        };
    }

    filing_kind!(acquisition_cursor, "ACQUIRE");
    filing_kind!(loss_cursor, "LOSE");
    filing_kind!(leave_cursor, "LEAVE");
    filing_kind!(resume_cursor, "RESUME");
    filing_kind!(birthday_cursor, "AGE60");
    filing_kind!(work_confirmation_cursor, "WORK_CONFIRMATION");
    filing_kind!(separation_certificate_cursor, "SEPARATION_CERTIFICATE");
    filing_kind!(requested_acquisition_cursor, "ACQUIRE_REQUESTED");
    filing_kind!(monthly_remuneration_cursor, "MONTHLY_REMUNERATION");

    #[test]
    fn supplementary_cursor_refuses_unknown_kinds_agencies_and_malformed_boundaries() {
        for prefix in [
            "WORK_CONFIRMATION_OTHER",
            "UNKNOWN_CASE_EI",
            "_EI",
            "WORK_CONFIRMATION_",
            "WORK_CONFIRMATION_EI_EXTRA",
            "WORK_CONFIRMATION_EXTRA_EI",
        ] {
            assert!(
                !valid_namespaced_id(&format!(
                    "insurance_filing_{prefix}:00000000-0000-0000-0000-000000000001"
                )),
                "{prefix}"
            );
        }
        for suffix in [
            "not-a-uuid",
            "",
            "00000000-0000-0000-0000-000000000001:extra",
        ] {
            assert!(
                !valid_namespaced_id(&format!("insurance_filing_WORK_CONFIRMATION_EI:{suffix}")),
                "{suffix}"
            );
        }
    }
}
