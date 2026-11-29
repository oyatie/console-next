// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KpiMetric {
    CompletedCount,
    AverageResponseSpeed,
    CompletionDurationAndDueCompliance,
    RevisitRate,
    DelayRateAndReasonDistribution,
    InspectionPlanCompletionRate,
    P1AcceptanceRate,
}

/// Stable catalog identity for a metric produced by calculate_kpi_report.
/// Bump its revision whenever the metric's population, units or calculation changes.
pub struct KpiDefinition {
    pub id: Uuid,
    pub metric: KpiMetric,
    pub revision: u16,
}

pub const KPI_DEFINITIONS: &[KpiDefinition] = &[
    KpiDefinition {
        id: Uuid::from_u128(0xca342321bbef4908b9df6dd001ecb47e),
        metric: KpiMetric::CompletedCount,
        revision: 1,
    },
    KpiDefinition {
        id: Uuid::from_u128(0xcedfd8e179fb409cbe97f01e3fd9cd03),
        metric: KpiMetric::AverageResponseSpeed,
        revision: 1,
    },
    KpiDefinition {
        id: Uuid::from_u128(0x2aaaeff50a934f98ac1b20e4bef064da),
        metric: KpiMetric::CompletionDurationAndDueCompliance,
        revision: 1,
    },
    KpiDefinition {
        id: Uuid::from_u128(0x267162982df547ea865ac2c6be11513a),
        metric: KpiMetric::RevisitRate,
        revision: 1,
    },
    KpiDefinition {
        id: Uuid::from_u128(0x9c4ad5e85652454b8e0c3d178dbd4ca1),
        metric: KpiMetric::DelayRateAndReasonDistribution,
        revision: 1,
    },
    KpiDefinition {
        id: Uuid::from_u128(0xa4daa1d699d343ebb0757845534a7a88),
        metric: KpiMetric::InspectionPlanCompletionRate,
        revision: 1,
    },
    KpiDefinition {
        id: Uuid::from_u128(0xbe689c73bb84449ea4b128782462115e),
        metric: KpiMetric::P1AcceptanceRate,
        revision: 1,
    },
];
