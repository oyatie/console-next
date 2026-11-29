// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDiaryBody {
    pub previous_results: String,
    pub today_plans: String,
    pub urgent_actions: Vec<WorkDiaryActionEntry>,
    pub source_notes: Vec<ExportSourceNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDiaryActionEntry {
    pub site_name: String,
    pub management_no: String,
    pub diagnosis: String,
    pub action_taken: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkDiaryStatus {
    Draft,
    Confirmed,
}

impl WorkDiaryStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::Confirmed => "CONFIRMED",
        }
    }

    pub fn from_db_str(value: &str) -> Result<Self, console_kernel_core::KernelError> {
        match value {
            "DRAFT" => Ok(Self::Draft),
            "CONFIRMED" => Ok(Self::Confirmed),
            other => Err(console_kernel_core::KernelError::validation(format!(
                "unknown work diary status {other:?}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDiaryDraft {
    pub id: uuid::Uuid,
    #[serde(with = "iso_date")]
    pub date: time::Date,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: Timestamp,
    pub status: WorkDiaryStatus,
    pub body: WorkDiaryBody,
    pub confirmed_by: Option<UserId>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub confirmed_at: Option<Timestamp>,
}
