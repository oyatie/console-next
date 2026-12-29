//! Read effective settings once per distinct employer in a records request.
use std::collections::{BTreeMap, HashMap, HashSet};

use console_attendance_application::records::thresholds::{KEYS, from_settings};
use console_attendance_domain::records::Thresholds;
use console_kernel_core::OrgId;
use console_platform_db::settings_read::{
    OverrideRow, SettingKey, SettingScope, load_rows_in_tx, resolve_loaded,
};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;

#[derive(Default)]
pub(crate) struct RecordSettings(HashMap<Option<Uuid>, Employer>);

/// What one employer has set, from when, and what holds now.
struct Employer {
    chain: Vec<SettingScope>,
    rows: BTreeMap<SettingKey, Vec<OverrideRow>>,
    now: Thresholds,
}

fn resolve(
    chain: &[SettingScope],
    rows: &BTreeMap<SettingKey, Vec<OverrideRow>>,
    as_of: OffsetDateTime,
) -> Result<Thresholds, ScheduleStoreError> {
    let resolved = KEYS.map(|key| {
        let rows = rows.get(&key).map_or(&[][..], Vec::as_slice);
        (key, resolve_loaded(key, rows, chain, as_of))
    });
    from_settings(&resolved.into())
        .map_err(|_| ScheduleStoreError::Corrupt("attendance thresholds"))
}

impl RecordSettings {
    pub(crate) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        entities: impl IntoIterator<Item = Option<Uuid>>,
    ) -> Result<Self, ScheduleStoreError> {
        let mut settings = Self::default();
        settings.add(tx, org, entities).await?;
        Ok(settings)
    }

    /// Reads the settings of those employers that are not here yet.
    pub(crate) async fn add(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        entities: impl IntoIterator<Item = Option<Uuid>>,
    ) -> Result<(), ScheduleStoreError> {
        let mut entities = entities.into_iter().collect::<HashSet<_>>();
        entities.retain(|entity| !self.0.contains_key(entity));
        if entities.is_empty() {
            return Ok(());
        }
        let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
            .fetch_one(tx.as_mut())
            .await?;
        for entity in entities {
            let (chain, rows) = load_rows_in_tx(tx.as_mut(), OrgId::from_uuid(org), &KEYS, entity)
                .await
                .map_err(|_| ScheduleStoreError::Corrupt("attendance settings"))?;
            let now = resolve(&chain, &rows, now)?;
            self.0.insert(entity, Employer { chain, rows, now });
        }
        Ok(())
    }

    pub(crate) fn for_entity(
        &self,
        entity: Option<Uuid>,
    ) -> Result<Thresholds, ScheduleStoreError> {
        self.employer(entity).map(|employer| employer.now)
    }

    /// The settings that held at `as_of`, as for a month closed then.
    pub(crate) fn at(
        &self,
        entity: Option<Uuid>,
        as_of: OffsetDateTime,
    ) -> Result<Thresholds, ScheduleStoreError> {
        let employer = self.employer(entity)?;
        resolve(&employer.chain, &employer.rows, as_of)
    }

    fn employer(&self, entity: Option<Uuid>) -> Result<&Employer, ScheduleStoreError> {
        let employer = self.0.get(&entity);
        employer.ok_or(ScheduleStoreError::Corrupt("attendance setting scope"))
    }
}
