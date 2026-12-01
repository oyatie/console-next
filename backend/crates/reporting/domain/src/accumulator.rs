// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// Retains one set of counters per scope. API summaries skip source ID tracking;
/// callers inspecting individual work orders may request that additional index.
#[derive(Default)]
pub struct KpiAccumulator {
    builders: BTreeMap<KpiRollupScope, KpiRollupBuilder>,
    source_ids: bool,
}
impl KpiAccumulator {
    #[must_use]
    pub fn with_source_ids() -> Self {
        Self {
            source_ids: true,
            ..Self::default()
        }
    }

    fn scopes(
        region: RegionId,
        branch: BranchId,
        technician: Option<UserId>,
    ) -> impl Iterator<Item = KpiRollupScope> {
        [
            KpiRollupScope::Company,
            KpiRollupScope::Region(region),
            KpiRollupScope::Branch(branch),
        ]
        .into_iter()
        .chain(technician.map(KpiRollupScope::Technician))
    }
    pub fn add_work_order(&mut self, record: &KpiInputRecord) {
        for scope in Self::scopes(record.region_id, record.branch_id, record.technician_id) {
            self.builders
                .entry(scope)
                .or_default()
                .push(record, self.source_ids);
        }
    }
    pub fn add_inspection(&mut self, record: &KpiInspectionRecord) {
        for scope in Self::scopes(
            record.region_id,
            record.branch_id,
            Some(record.technician_id),
        ) {
            self.builders
                .entry(scope)
                .or_default()
                .push_inspection(record);
        }
    }
    pub fn add_dispatch(&mut self, record: &KpiP1Record) {
        for scope in Self::scopes(record.region_id, record.branch_id, record.technician_id) {
            self.builders.entry(scope).or_default().push_p1(record);
        }
    }
    #[must_use]
    pub fn finish(
        self,
        period: Period,
        requested_scope: KpiScope,
        unavailable_metrics: Vec<UnavailableMetric>,
    ) -> KpiReport {
        KpiReport {
            period,
            requested_scope,
            rollups: self
                .builders
                .into_iter()
                .map(|(scope, builder)| builder.finish(scope))
                .collect(),
            unavailable_metrics,
        }
    }
}
