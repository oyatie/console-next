// SPDX-License-Identifier: LicenseRef-Proprietary
//! Month close board DTOs and batched access-logged read handler.
use crate::*;

#[derive(Serialize)]
pub(crate) struct MonthCloseItemDto {
    pub(crate) branch_scope: String,
    pub(crate) closed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) close: Option<MonthCloseDto>,
    pub(crate) open_exceptions: i64,
    pub(crate) pending_leave: i64,
}

#[derive(Serialize)]
pub(crate) struct MonthCloseBoardDto {
    pub(crate) month: String,
    pub(crate) items: Vec<MonthCloseItemDto>,
}

#[derive(Serialize)]
pub(crate) struct CloseAttestationDto {
    pub(crate) id: String,
    pub(crate) month: String,
    pub(crate) branch_scope: String,
    pub(crate) attested_by: String,
    pub(crate) state_digest: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) attested_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) expires_at: OffsetDateTime,
}

impl From<console_attendance_application::CloseAttestationRead> for CloseAttestationDto {
    fn from(v: console_attendance_application::CloseAttestationRead) -> Self {
        Self {
            id: v.id.to_string(),
            month: v.month.to_string(),
            branch_scope: v.branch_id.map_or_else(|| "org".into(), |i| i.to_string()),
            attested_by: v.attested_by.to_string(),
            state_digest: v.state_digest,
            attested_at: v.attested_at.to_offset(UtcOffset::UTC),
            expires_at: v.expires_at.to_offset(UtcOffset::UTC),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CloseListQuery {
    month: String,
    branch_id: Option<Uuid>,
}
pub(crate) async fn list_closes(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    AttendanceQuery(q): AttendanceQuery<CloseListQuery>,
) -> Result<Json<MonthCloseBoardDto>, RestError> {
    let p = principal(&state, &headers).await?;
    require_for_branch(&p, READ, q.branch_id)?;
    record_read("closes");
    let month = AttendanceDateRange::selected_month_with_buffer(&q.month)
        .map_err(|error| {
            RestError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation",
                error.to_string(),
            )
        })?
        .from;
    let closes = state
        .store
        .list_closes(&scope(&p), q.branch_id, month)
        .await
        .map_err(RestError::store)?;
    let preflight = if closes.is_empty() {
        let preflight = state
            .store
            .close_checks(
                &scope(&p),
                &CloseMonth {
                    month: q.month.clone(),
                    branch_scope: q.branch_id,
                    attest: false,
                    second_attestation_id: None,
                },
            )
            .await
            .map_err(RestError::store)?;
        Some(preflight)
    } else {
        None
    };
    let mut subjects: Vec<_> = closes
        .iter()
        .flat_map(|close| {
            std::iter::once(close.attested_by).chain(close.amendments.iter().map(|a| a.actor))
        })
        .collect();
    subjects.sort_unstable();
    subjects.dedup();
    audit::read_record(
        &state,
        &p,
        console_platform_request_context::audit_context::access_log::AccessRecord {
            action: "attendance.closes_read",
            target_type: "attendance_month_close",
            target_id: q.month.clone(),
            subject_ids: &[],
            reader_subject: None,
            details: serde_json::json!({}),
        },
        &subjects,
    )
    .await?;
    let open = |checks: &[console_attendance_application::CloseCheckRead],
                key: &str|
     -> Result<i64, RestError> {
        checks
            .iter()
            .find(|check| check.key == key)
            .and_then(|check| check.note.as_deref())
            .and_then(|note| note.parse().ok())
            .ok_or_else(|| {
                RestError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "close checks are invalid",
                )
            })
    };
    let items = if let Some(preflight) = preflight {
        vec![MonthCloseItemDto {
            branch_scope: q
                .branch_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "org".into()),
            closed: false,
            close: None,
            open_exceptions: open(&preflight.checks, "open_exceptions")?,
            pending_leave: open(&preflight.checks, "pending_leave")?,
        }]
    } else {
        closes
            .into_iter()
            .map(|close| {
                let open_exceptions = open(&close.checks, "open_exceptions")?;
                let pending_leave = open(&close.checks, "pending_leave")?;
                Ok(MonthCloseItemDto {
                    branch_scope: close
                        .branch_id
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| "org".into()),
                    closed: true,
                    close: Some(MonthCloseDto::from(close)),
                    open_exceptions,
                    pending_leave,
                })
            })
            .collect::<Result<Vec<_>, RestError>>()?
    };
    Ok(Json(MonthCloseBoardDto {
        month: q.month,
        items,
    }))
}
