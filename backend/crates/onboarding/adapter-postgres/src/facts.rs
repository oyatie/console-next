//! [`SetupFacts`] and the [`Records`] behind them, from the tenant's rows, in
//! the caller's transaction.

use console_identity_adapter_postgres::second_person::{HolderCapability, PgHolderResolver};
use console_identity_application::holders::HolderResolver;
use console_kernel_core::OrgId;
use console_onboarding_domain::{PreviewDetails, Record, Records, SetupFacts};
use console_settings_adapter_postgres::approval_route_configured_in_tx;
use console_settings_domain::SettingKey;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::PgOnboardingError;
use crate::people_facts::Reach;

/// decisions.md #7's `tenant_security_contacts` store is not built
/// yet (identity face, `/api/v1/security-contact`). Until it lands the fact
/// is unavailable and neither the rail nor the preview mentions it; flip this
/// and read the store when it does (INTEG request).
const SECURITY_CONTACT_STORE_AVAILABLE: bool = false;
const OVERTIME_RULE_STORE_AVAILABLE: bool = true;

/// The live legal entities, registrations, workplaces and today's placements and
/// four-social-insurance status, as the legal entity and workplace panels read them
/// (latest revision as of today).
macro_rules! base {
    () => {
        "WITH today AS (SELECT (now() AT TIME ZONE 'Asia/Seoul')::date AS d), \
     live AS (SELECT a.workplace_id FROM employment_assignments a, today \
              WHERE a.superseded_at IS NULL AND a.workplace_id IS NOT NULL AND a.valid_from <= today.d \
                AND (a.valid_to IS NULL OR a.valid_to > today.d)), \
     ent AS (SELECT e.*, (SELECT x.name FROM legal_entity_revisions x, today WHERE x.legal_entity_id = e.id \
                          ORDER BY x.effective_from > today.d, abs(x.effective_from - today.d), x.version DESC LIMIT 1) AS label \
             FROM legal_entities e WHERE e.voided_at IS NULL AND e.closed_on IS NULL), \
     reg AS (SELECT r.*, (SELECT x.name FROM legal_entity_revisions x, today WHERE x.legal_entity_id = r.legal_entity_id \
                          ORDER BY x.effective_from > today.d, abs(x.effective_from - today.d), x.version DESC LIMIT 1) AS label \
             FROM business_registrations r WHERE r.voided_at IS NULL AND r.closed_on IS NULL), \
     wp AS (SELECT w.*, (SELECT x.name FROM workplace_revisions x, today WHERE x.workplace_id = w.id \
                         ORDER BY x.effective_from > today.d, abs(x.effective_from - today.d), x.version DESC LIMIT 1) AS label \
            FROM workplaces w WHERE w.voided_at IS NULL AND w.closed_on IS NULL), \
     ins AS (SELECT DISTINCT ON (i.workplace_id, i.insurer) i.workplace_id, i.status \
             FROM workplace_insurance_revisions i, today WHERE i.workplace_id IN (SELECT id FROM wp) \
             ORDER BY i.workplace_id, i.insurer, i.effective_from > today.d, abs(i.effective_from - today.d), i.version DESC) "
    };
}

/// One row per record a counted preview line is about (company-49/-53): a
/// workplace is listed once per line however many of its four social insurances are
/// short. Each line lists its records in the stored order (legal entity, then its
/// workplaces), as the
/// breakdown and the chart do. A legal entity whose registration number leaves its kind
/// open (classes 80 and 82) is not held for the kind: payroll setup asks it. A pending
/// number tells nothing, so that legal entity is still asked.
const RECORDS: &str = concat!(
    base!(),
    "SELECT x.code, x.kind, x.id::text AS id, COALESCE(x.label, '') AS name, x.entity::text AS entity FROM ( \
       SELECT 'entity_needs_confirmation' AS code, 'legal_entity' AS kind, id, label, id AS entity FROM ent \
         WHERE needs_confirmation AND biz_kind IS NULL AND NOT EXISTS (SELECT 1 FROM reg WHERE reg.legal_entity_id = ent.id AND reg.brn IS NOT NULL) \
       UNION ALL SELECT 'entity_without_registration', 'legal_entity', id, label, id FROM ent \
         WHERE NOT EXISTS (SELECT 1 FROM reg WHERE reg.legal_entity_id = ent.id) \
       UNION ALL SELECT 'no_primary_workplace', 'legal_entity', id, label, id FROM ent \
         WHERE primary_workplace_id IS NULL OR NOT EXISTS (SELECT 1 FROM wp WHERE wp.id = ent.primary_workplace_id) \
       UNION ALL SELECT 'registration_needs_confirmation', 'registration', id, label, legal_entity_id FROM reg WHERE needs_confirmation \
       UNION ALL SELECT 'registration_unverified', 'registration', id, label, legal_entity_id FROM reg WHERE registration_verification_tier(id,brn,NULL) = 'NONE' \
       UNION ALL SELECT 'workplace_incomplete', 'workplace', id, label, legal_entity_id FROM wp \
         WHERE default_branch_id IS NULL \
       UNION ALL SELECT 'staffed_workplace_without_registration', 'workplace', id, label, legal_entity_id FROM wp \
         WHERE registration_id IS NULL AND not_registered_reason_code IS NULL AND id IN (SELECT workplace_id FROM live) \
       UNION ALL SELECT 'workplace_without_registration', 'workplace', id, label, legal_entity_id FROM wp \
         WHERE registration_id IS NULL AND not_registered_reason_code IS NULL AND id NOT IN (SELECT workplace_id FROM live) \
       UNION ALL SELECT 'insurance_not_established_with_people', 'workplace', id, label, legal_entity_id FROM wp \
         WHERE id IN (SELECT workplace_id FROM ins WHERE status = 'NOT_ESTABLISHED') AND id IN (SELECT workplace_id FROM live) \
       UNION ALL SELECT 'insurance_numbers_pending', 'workplace', id, label, legal_entity_id FROM wp \
         WHERE id IN (SELECT workplace_id FROM ins WHERE status = 'ESTABLISHED_NUMBER_PENDING') \
       UNION ALL SELECT 'workplace_opening_not_entered', 'workplace', id, label, legal_entity_id FROM wp \
         WHERE entity_workplace_entered_opening(id) IS NULL \
     ) x LEFT JOIN legal_entities e ON e.id = x.entity \
       LEFT JOIN workplaces w ON x.kind = 'workplace' AND w.id = x.id \
       LEFT JOIN business_registrations r ON x.kind = 'registration' AND r.id = x.id \
     ORDER BY x.code, e.sort_order NULLS LAST, e.created_at, x.entity, \
       w.sort_order NULLS LAST, COALESCE(w.created_at, r.created_at), x.id"
);

/// The module list only needs to know whether each prerequisite exists.
pub(crate) async fn module_prerequisites(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<console_onboarding_domain::ModulePrerequisites, PgOnboardingError> {
    let row = sqlx::query(concat!(
        base!(),
        "SELECT EXISTS (SELECT 1 FROM ent) AS has_entity, \
                EXISTS (SELECT 1 FROM wp) AS has_workplace, \
                EXISTS (SELECT 1 FROM employees WHERE merged_into_employee_id IS NULL \
                  AND entity_employed_on(entity_today(), hire_on, exit_on, employment_status)) AS has_employee"
    ))
    .fetch_one(tx.as_mut())
    .await?;
    Ok(console_onboarding_domain::ModulePrerequisites {
        has_entity: row.try_get("has_entity")?,
        has_workplace: row.try_get("has_workplace")?,
        has_employee: row.try_get("has_employee")?,
    })
}

const SCALARS: &str = concat!(
    base!(),
    "SELECT \
       (SELECT count(*) FROM ent) AS entities, \
       (SELECT count(*) FROM reg) AS registrations, \
       (SELECT count(*) FROM wp) AS workplaces, \
       (SELECT count(*) FROM department_unit_ids()) AS org_units, \
       EXISTS (SELECT 1 FROM tenant_phase_events WHERE kind = 'ORG_STEP_SKIPPED') AS org_step_skipped, \
       (SELECT count(*) FROM employees WHERE entity_employed_on(entity_today(), hire_on, exit_on, employment_status) AND merged_into_employee_id IS NULL) AS employees, \
       (SELECT count(*) FROM employees e WHERE entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AND e.merged_into_employee_id IS NULL \
          AND NOT EXISTS (SELECT 1 FROM users u JOIN auth_webauthn_credentials c ON c.user_id = u.id WHERE u.employee_id = e.id)) AS not_signed_in, \
       (SELECT count(*) FROM employees WHERE employment_status = 'PRE_HIRE' AND merged_into_employee_id IS NULL) AS starting_later, \
       EXISTS (SELECT 1 FROM tenant_phase_events WHERE kind = 'EMPLOYEES_STEP_DEFERRED') AS employees_deferred, \
       (SELECT count(*) FROM access_roles WHERE status <> 'RETIRED') AS tenant_roles, \
       EXISTS (SELECT 1 FROM tenant_phase_events WHERE kind = 'ROLES_STEP_SKIPPED') AS roles_skipped, \
       EXISTS (SELECT 1 FROM overtime_rule_attestations) AS overtime_attested, \
       EXISTS (SELECT 1 FROM tenant_phase_events WHERE kind = 'OVERTIME_STEP_SKIPPED') AS overtime_skipped, \
       (SELECT count(*) FROM employment_assignments WHERE superseded_at IS NULL AND cause = 'MIGRATION_UNMAPPED') AS unmapped, \
       (SELECT count(*) FROM org_change_requests WHERE status = 'IN_APPROVAL') AS in_approval, \
       (SELECT count(*) FROM audit_events WHERE org_id = NULLIF(current_setting('app.current_org', true), '')::uuid \
          AND classification_badges @> ARRAY['setup']) AS setup_writes, \
       (SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = $1) AS own_passkeys"
);

async fn records(tx: &mut Transaction<'_, Postgres>) -> Result<Records, PgOnboardingError> {
    // Planned anew for each company, as in `people_facts`.
    let rows = sqlx::query(RECORDS)
        .persistent(false)
        .fetch_all(tx.as_mut())
        .await?;
    let mut out = Records::new();
    for r in rows {
        out.entry(r.try_get::<String, _>("code")?)
            .or_default()
            .push(Record {
                kind: r.try_get("kind")?,
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                legal_entity_id: r.try_get("entity")?,
            });
    }
    Ok(out)
}

/// Accounts Cedar lets decide an org change over the whole tenant (the ops
/// account through `platform.ops`), and how many of them are not `actor`.
/// A slice that does not compile or decide counts as no holder (fail closed).
/// one slice per active account; the pilot has a handful (ops + HR
/// workers). Batch the subjects if a routed tenant ever holds hundreds.
async fn org_change_deciders(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
) -> Result<(i64, i64), PgOnboardingError> {
    let holders = PgHolderResolver {
        tx,
        org,
        capability: HolderCapability::OrgChangeDecide,
        exclude_account: None,
        exclude_employee: None,
        include_ops: true,
        now: time::OffsetDateTime::now_utc(),
    }
    .resolve()
    .await?;
    let total = i64::try_from(holders.len()).unwrap_or(i64::MAX);
    Ok((total, total - i64::from(holders.contains(&actor))))
}

fn count(records: &Records, code: &str) -> i64 {
    records
        .get(code)
        .map_or(0, |r| i64::try_from(r.len()).unwrap_or(i64::MAX))
}

pub(crate) async fn permission_facts(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    phase_is_setup: bool,
) -> Result<SetupFacts, PgOnboardingError> {
    Ok(SetupFacts {
        phase_is_setup,
        // What routes from go-live: setup routes nothing, but go-live asks for the approver.
        org_change_routed: approval_route_configured_in_tx(
            tx.as_mut(),
            org,
            SettingKey::ApprovalPolicyOrgStructure,
        )
        .await?,
        security_contact_store_available: SECURITY_CONTACT_STORE_AVAILABLE,
        overtime_rule_store_available: OVERTIME_RULE_STORE_AVAILABLE,
        ..SetupFacts::default()
    })
}

pub(crate) async fn setup_facts(
    tx: &mut Transaction<'_, Postgres>,
    actor: (OrgId, Uuid),
    phase_is_setup: bool,
) -> Result<(SetupFacts, Records, PreviewDetails), PgOnboardingError> {
    load(tx, actor, phase_is_setup, true, None).await
}

/// The checklist's facts over the viewer's `reach` (`None`: the whole tenant). Tenant-wide settings, roles and the
/// viewer's own passkeys are the same for every viewer.
pub(crate) async fn checklist_facts(
    tx: &mut Transaction<'_, Postgres>,
    actor: (OrgId, Uuid),
    phase_is_setup: bool,
    reach: Option<&Reach>,
) -> Result<SetupFacts, PgOnboardingError> {
    Ok(load(tx, actor, phase_is_setup, false, reach).await?.0)
}

async fn load(
    tx: &mut Transaction<'_, Postgres>,
    (org, actor): (OrgId, Uuid),
    phase_is_setup: bool,
    detailed: bool,
    reach: Option<&Reach>,
) -> Result<(SetupFacts, Records, PreviewDetails), PgOnboardingError> {
    let permissions = permission_facts(tx, org, phase_is_setup).await?;
    let org_change_routed = permissions.org_change_routed;
    let r = sqlx::query(SCALARS)
        .persistent(false)
        .bind(actor)
        .fetch_one(tx.as_mut())
        .await?;
    let mut listed = records(tx).await?;
    // The structure's counts and records follow the viewer's org grants; the people's follow its HR grants.
    let structure = match reach.and_then(|reach| reach.org.as_ref()) {
        Some(scope) => Some(crate::people_facts::scoped(tx, scope).await?),
        None => None,
    };
    let staff = match reach.and_then(|reach| reach.people.as_ref()) {
        Some(scope) => Some(crate::people_facts::scoped(tx, scope).await?),
        None => None,
    };
    if let Some(structure) = &structure {
        for records in listed.values_mut() {
            records.retain(|record| structure.holds(record));
        }
    }
    let people = if let Some(staff) = &staff {
        staff.people
    } else if detailed {
        listed.extend(crate::people_facts::records(tx).await?);
        [
            "unplaced_people",
            "unresolved_departments",
            "people_without_department",
            "entity_unknown_people",
        ]
        .map(|code| count(&listed, code))
    } else {
        crate::people_facts::counts(tx).await?
    };
    let (access, mut details) =
        crate::access_facts::load(tx, org, detailed || phase_is_setup).await?;
    if detailed {
        details.account_facts = crate::account_facts::load(tx).await?;
    }
    let (terms_accepted, terms_version) = crate::terms::acceptance(tx).await?;
    details.terms_version = terms_version;
    if detailed {
        details.breakdown = crate::people_facts::breakdown(tx).await?;
    }
    // decisions #26: nothing reads the deciders under approval.policy = none.
    let (approvers, others) = if org_change_routed {
        org_change_deciders(tx, org, actor).await?
    } else {
        (0, 0)
    };
    let facts = SetupFacts {
        phase_is_setup,
        terms_accepted,
        entities: structure
            .as_ref()
            .map_or_else(|| r.try_get("entities"), |s| Ok(s.entities))?,
        entities_needing_confirmation: count(&listed, "entity_needs_confirmation"),
        entities_without_registration: count(&listed, "entity_without_registration"),
        registrations: structure
            .as_ref()
            .map_or_else(|| r.try_get("registrations"), |s| Ok(s.registrations))?,
        registrations_needing_confirmation: count(&listed, "registration_needs_confirmation"),
        registrations_unverified: count(&listed, "registration_unverified"),
        entities_without_primary_workplace: count(&listed, "no_primary_workplace"),
        workplaces: structure
            .as_ref()
            .map_or_else(|| r.try_get("workplaces"), |s| Ok(s.workplaces))?,
        workplaces_incomplete: count(&listed, "workplace_incomplete"),
        staffed_workplaces_without_registration: count(
            &listed,
            "staffed_workplace_without_registration",
        ),
        empty_workplaces_without_registration: count(&listed, "workplace_without_registration"),
        org_units: structure
            .as_ref()
            .map_or_else(|| r.try_get("org_units"), |s| Ok(s.org_units))?,
        org_step_skipped: r.try_get("org_step_skipped")?,
        org_change_approvers: approvers,
        other_eligible_holders: others,
        security_contact_recorded: false,
        security_contact_store_available: permissions.security_contact_store_available,
        employees: staff
            .as_ref()
            .map_or_else(|| r.try_get("employees"), |s| Ok(s.employees))?,
        employees_starting_later: staff
            .as_ref()
            .map_or_else(|| r.try_get("starting_later"), |s| Ok(s.starting_later))?,
        employees_step_deferred: r.try_get("employees_deferred")?,
        people_not_signed_in: match staff {
            Some(_) => None,
            None => Some(r.try_get("not_signed_in")?),
        },
        unplaced_people: people[0],
        unresolved_departments: people[1],
        people_without_department: people[2],
        entity_unknown_people: people[3],
        tenant_roles: r.try_get("tenant_roles")?,
        roles_step_skipped: r.try_get("roles_skipped")?,
        overtime_rule_store_available: permissions.overtime_rule_store_available,
        overtime_rule_attested: r.try_get("overtime_attested")?,
        overtime_step_skipped: r.try_get("overtime_skipped")?,
        unmapped_assignments: staff
            .as_ref()
            .map_or_else(|| r.try_get("unmapped"), |s| Ok(s.unmapped))?,
        insurance_not_established_with_people: count(
            &listed,
            "insurance_not_established_with_people",
        ),
        insurance_numbers_pending: count(&listed, "insurance_numbers_pending"),
        org_changes_in_approval: r.try_get("in_approval")?,
        setup_writes: r.try_get("setup_writes")?,
        own_passkeys: r.try_get("own_passkeys")?,
        org_change_routed,
        ..access
    };
    Ok((facts, listed, details))
}
