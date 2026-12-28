// SPDX-License-Identifier: LicenseRef-Proprietary
//! One validation and authorization path for previews and writes.
mod check;

use crate::{Actor, ChangeFacts, ChangeSetting, NewOverride, SettingsStore};
use check::{check_at, start};
use console_kernel_core::{KernelError, SettingVersionId, Timestamp};
use console_settings_domain::{
    Direction, LOOSENING_DELAY, OverrideRow, SettingError, SettingKey, SettingValue,
    WorkerFavorable, resolve_chain,
};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScopeImpact {
    pub affected_people_count: i64,
    pub out_of_scope_people_count: i64,
    pub disfavored_people_count: i64,
}

#[derive(Debug)]
pub enum ChangeError {
    Refused(KernelError),
    TooSoon {
        error: KernelError,
        earliest: Timestamp,
    },
    Stale {
        error: KernelError,
        current_version: Option<SettingVersionId>,
    },
}

impl From<KernelError> for ChangeError {
    fn from(error: KernelError) -> Self {
        Self::Refused(error)
    }
}

impl From<SettingError> for ChangeError {
    fn from(error: SettingError) -> Self {
        match error {
            SettingError::LooseningTooSoon { earliest, .. } => Self::TooSoon {
                error: KernelError::conflict(error.to_string())
                    .with_code("setting_loosening_too_soon")
                    .with_field("effective_from"),
                earliest,
            },
            other => Self::Refused(other.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingChangePlan {
    pub key: SettingKey,
    pub scope_entity_id: Option<Uuid>,
    pub value: SettingValue,
    #[serde(with = "time::serde::rfc3339")]
    pub effective_from: Timestamp,
    pub direction: Direction,
    pub path: &'static str,
    pub requires: Requirements,
    #[serde(with = "time::serde::rfc3339")]
    pub earliest_effective_from: Timestamp,
    pub in_force: InForce,
    pub reaches: Reach,
    /// Looser values planned for the same place that this change takes back.
    pub ends: Vec<PlannedValue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedValue {
    pub id: Uuid,
    pub value: SettingValue,
    #[serde(with = "time::serde::rfc3339")]
    pub effective_from: Timestamp,
}

impl From<OverrideRow> for PlannedValue {
    fn from(row: OverrideRow) -> Self {
        Self {
            id: row.id,
            value: row.value,
            effective_from: row.effective_from,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct InForce {
    pub value: Option<SettingValue>,
    pub version: Option<SettingVersionId>,
    pub scope_entity_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Reach {
    pub scope_entity_id: Option<Uuid>,
    pub keeps_own_value: Vec<Uuid>,
    pub affected_people_count: i64,
    pub out_of_scope_people_count: i64,
    pub disfavored_people_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Requirements {
    pub reason: bool,
    pub step_up: bool,
    pub second_person: bool,
    pub worker_consent: bool,
}

pub async fn plan_setting<S, A>(
    store: &mut S,
    mut authorize_change: A,
    actor: Actor,
    cmd: ChangeSetting,
    dry_run: bool,
) -> Result<(SettingChangePlan, NewOverride), ChangeError>
where
    S: SettingsStore + Send,
    A: FnMut(&ChangeFacts) -> Result<(), KernelError> + Send,
{
    let key: SettingKey = cmd.key.parse().map_err(|_| crate::unknown_key(&cmd.key))?;
    let reason = store
        .validate_reason(&cmd.reason_code, cmd.reason_note.as_deref())
        .await?;
    let facts = store.facts().await?;
    // Setup applies now: a date after go-live would land with no step-up or wait. Once a payroll
    // is paid the loosening delay holds even in setup, so the date it names stays.
    let asked = cmd
        .effective_from
        .filter(|_| !(facts.setup && facts.onboarding));
    let scope = store.rows(key, cmd.scope_entity_id).await?;
    // Check authority before version or loosening refusals reveal the current value.
    authorize_change(&ChangeFacts {
        resource_entities: scope.chain.clone(),
        key,
        direction: Direction::Neutral,
        step_up: dry_run,
        scope_entity_id: cmd.scope_entity_id,
        setup: facts.setup,
    })?;
    let current = match resolve_chain(key, &scope.rows, &scope.chain, facts.now) {
        Ok(resolved) => Some(resolved),
        Err(SettingError::FactUndeclared(_)) => None,
        Err(other) => return Err(other.into()),
    };
    let current_version = current.map(|r| r.version);
    if cmd.expected_version.is_some() && cmd.expected_version != current_version {
        return Err(ChangeError::Stale {
            error: KernelError::conflict("the setting changed; reload its current value")
                .with_code("setting_version_stale")
                .with_field("expected_version"),
            current_version,
        });
    }
    let in_force = current.map(|resolved| resolved.value);
    let (effective_from, (accepted, ended)) = start(asked, facts.now, |at| {
        check_at(key, &cmd, &facts, &scope, in_force, at)
    })?;
    // A preview tells whom it reaches; a write counts only where the workers may have to agree.
    let impact = if dry_run || key.def().worker_favorable != WorkerFavorable::Neutral {
        store
            .scope_impact(key, cmd.scope_entity_id, accepted.value, effective_from)
            .await?
    } else {
        ScopeImpact::default()
    };
    // What a company enters before go-live is the rule it already has.
    let worker_consent = !facts.setup && impact.disfavored_people_count > 0;
    if worker_consent && !dry_run && !cmd.worker_consent {
        return Err(
            KernelError::validation("the workers' consent has to be confirmed first")
                .with_code("setting_worker_consent_required")
                .with_field("worker_consent")
                .into(),
        );
    }
    let needs_step_up = accepted.direction == Direction::Loosen && !facts.setup;
    let delayed = needs_step_up && !facts.onboarding;
    let step_up_assertion_id = if needs_step_up && !dry_run {
        store
            .record_step_up(actor, cmd.scope_entity_id, key, &accepted.value)
            .await?
    } else {
        None
    };
    authorize_change(&ChangeFacts {
        resource_entities: scope.chain,
        key,
        direction: accepted.direction,
        step_up: dry_run || step_up_assertion_id.is_some(),
        scope_entity_id: cmd.scope_entity_id,
        setup: facts.setup,
    })?;
    let source = current_version.and_then(|version| match version {
        SettingVersionId::Override(id) => scope
            .rows
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| r.scope_entity_id),
        SettingVersionId::CodeDefault => None,
    });
    let plan = SettingChangePlan {
        key,
        scope_entity_id: cmd.scope_entity_id,
        value: accepted.value,
        effective_from,
        direction: accepted.direction,
        path: if delayed {
            "step_up_delayed"
        } else if needs_step_up {
            "step_up"
        } else {
            "direct"
        },
        requires: Requirements {
            reason: !facts.setup,
            step_up: needs_step_up,
            second_person: false,
            worker_consent,
        },
        earliest_effective_from: if delayed {
            facts.now + LOOSENING_DELAY
        } else {
            facts.now
        },
        in_force: InForce {
            value: in_force,
            version: current_version,
            scope_entity_id: source,
        },
        reaches: Reach {
            scope_entity_id: cmd.scope_entity_id,
            keeps_own_value: store
                .keeps_own_value(key, cmd.scope_entity_id, effective_from)
                .await?,
            affected_people_count: impact.affected_people_count,
            out_of_scope_people_count: impact.out_of_scope_people_count,
            disfavored_people_count: impact.disfavored_people_count,
        },
        ends: ended.into_iter().map(PlannedValue::from).collect(),
    };
    let row = NewOverride {
        key,
        scope_entity_id: cmd.scope_entity_id,
        value: accepted.value,
        effective_from,
        set_by: actor.user,
        reason_code: reason.code,
        reason_note: reason.note,
        step_up_assertion_id,
        now: facts.now,
    };
    Ok((plan, row))
}
