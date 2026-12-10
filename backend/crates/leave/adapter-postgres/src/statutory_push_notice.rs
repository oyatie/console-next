// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{Date, KernelError};
use console_leave_application::StatutoryPushCommand;
use console_leave_domain::{
    PromotionKind, PromotionTrack, first_round_window, second_round_deadline,
};

use crate::PgLeaveError;
use crate::statutory_push::PromotionRecord;

pub(crate) fn period_tag(track: PromotionTrack, period_end: Date) -> String {
    format!("{}-{period_end}", track.as_str())
}

pub(crate) fn promotion_dedup_key(
    kind: &str,
    target_employee_id: uuid::Uuid,
    round: i16,
    tag: &str,
) -> String {
    format!("leave-{kind}-{target_employee_id}-r{round}-{tag}")
}

pub(crate) const PROMOTION_PERIOD_SLOT_OCCUPIED: &str = "leave.promotion.period_slot_occupied";

pub(crate) fn ensure_same_period(
    record: &PromotionRecord,
    expected_source_id: &str,
    label: &str,
) -> Result<(), PgLeaveError> {
    if record.source_id.as_deref() == Some(expected_source_id) {
        return Ok(());
    }
    Err(KernelError::conflict(format!(
        "{label} is already recorded for a different leave period."
    ))
    .with_code(PROMOTION_PERIOD_SLOT_OCCUPIED)
    .into())
}

pub(crate) fn recorded_designated_dates(
    payload: &serde_json::Value,
) -> Result<Vec<Date>, PgLeaveError> {
    let Some(values) = payload.get("designated_dates").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .and_then(|text| {
                    Date::parse(text, &time::format_description::well_known::Iso8601::DATE).ok()
                })
                .ok_or_else(|| {
                    PgLeaveError::from(KernelError::internal(
                        "unable to parse designated dates on the recorded round 2 notice",
                    ))
                })
        })
        .collect()
}

pub(crate) fn statutory_basis_snapshot(
    command: &StatutoryPushCommand,
    round: i16,
    served_on: Date,
    designated_dates: &[Date],
) -> Result<serde_json::Value, PgLeaveError> {
    let mut basis = serde_json::json!({
        "statute": command.track.statute_paragraph(),
        "track": command.track.as_str(),
        "leave_period_end": command.leave_period_end.to_string(),
        "served_on": served_on.to_string(),
        "designated_dates": iso_dates(designated_dates),
    });
    match (command.kind, round) {
        (PromotionKind::Promotion, 1) => {
            let window = first_round_window(command.track, command.leave_period_end)
                .map_err(PgLeaveError::Domain)?;
            basis["first_round_window"] = serde_json::json!({
                "opens_on": window.opens_on.to_string(),
                "closes_on": window.closes_on.to_string(),
            });
        }
        (PromotionKind::Promotion, _) => {
            let deadline = second_round_deadline(command.track, command.leave_period_end)
                .map_err(PgLeaveError::Domain)?;
            basis["second_round_deadline"] = serde_json::json!(deadline.to_string());
        }
        (PromotionKind::Refusal, _) => {
            basis["refusal_authority"] = serde_json::json!(
                "대법원 2019다279283 (2020. 2. 27. 선고) — 노무수령 거부의사의 명확한 표시"
            );
        }
    }
    Ok(basis)
}

fn iso_dates(dates: &[Date]) -> Vec<String> {
    dates.iter().map(ToString::to_string).collect()
}

pub(crate) fn notice_body(
    command: &StatutoryPushCommand,
    round: i16,
    unused_days: &str,
    designated_dates: &[Date],
) -> (String, serde_json::Value) {
    let legal_basis = command.kind.legal_basis();
    let statute = command.track.statute_paragraph();
    let period_end = command.leave_period_end;
    match (command.kind, round) {
        (PromotionKind::Promotion, 1) => (
            "연차 사용 촉진 통지 (1차 촉구)".to_owned(),
            serde_json::json!({
                "kind": "promotion",
                "round": 1,
                "target": command.target_name,
                "unused_days": unused_days,
                "leave_period_end": period_end.to_string(),
                "legal_basis": format!("{statute}제1호"),
                "paragraphs": [
                    format!(
                        "{}. 기준일 현재 귀하의 미사용 연차 유급휴가는 {unused_days}일입니다.",
                        command.target_name
                    ),
                    format!(
                        "위 휴가는 {period_end}까지 사용하지 아니하면 소멸됩니다 \
                         (근로기준법 제60조제7항)."
                    ),
                    format!(
                        "{statute}제1호에 따라, 본 촉구를 받은 날부터 10일 이내에 \
                         미사용 휴가의 사용 시기를 정하여 서면으로 회신하여 주시기 바랍니다."
                    ),
                    "회신이 없으면 사용자가 사용 시기를 지정하여 다시 서면으로 통보합니다."
                        .to_owned(),
                ],
            }),
        ),
        (PromotionKind::Promotion, _) => (
            "연차 사용 촉진 통지 (2차 사용 시기 지정)".to_owned(),
            serde_json::json!({
                "kind": "promotion",
                "round": 2,
                "target": command.target_name,
                "unused_days": unused_days,
                "leave_period_end": period_end.to_string(),
                "designated_dates": iso_dates(designated_dates),
                "legal_basis": format!("{statute}제2호"),
                "paragraphs": [
                    format!(
                        "{}. 1차 촉구에 대한 회신이 없어, {statute}제2호에 따라 사용자가 \
                         미사용 연차 {unused_days}일 중 아래 날짜에 대하여 사용 시기를 \
                         지정하여 통보합니다.",
                        command.target_name
                    ),
                    format!("지정 사용 시기: {}", iso_dates(designated_dates).join(", ")),
                    "지정된 날에는 근로 제공 의무가 없으므로 출근하지 마시기 바랍니다."
                        .to_owned(),
                ],
            }),
        ),
        (PromotionKind::Refusal, _) => (
            "노무수령거부 통지".to_owned(),
            serde_json::json!({
                "kind": "refusal",
                "round": 2,
                "target": command.target_name,
                "unused_days": unused_days,
                "leave_period_end": period_end.to_string(),
                "designated_dates": iso_dates(designated_dates),
                "legal_basis": legal_basis,
                "paragraphs": [
                    format!(
                        "{}. 2차 통보로 지정된 아래 휴가일에 대하여 사용자는 노무의 수령을 \
                         거부합니다.",
                        command.target_name
                    ),
                    format!("노무수령 거부일: {}", iso_dates(designated_dates).join(", ")),
                    "해당 일에 출근하시더라도 업무 지시를 하지 않으며, 제공하시는 노무를 \
                     수령하지 않습니다."
                        .to_owned(),
                    format!(
                        "{legal_basis}에 따른 미사용수당 보상 의무의 면제 여부는 촉진 절차의 \
                         적법성과 실제 휴가 미사용 사실에 따라 결정되며, 본 통지가 그 효과를 \
                         확정하지 않습니다 (대법원 2019다279283)."
                    ),
                ],
            }),
        ),
    }
}

#[cfg(test)]
mod statutory_notice_tests {
    use super::*;
    use console_kernel_core::{LeavePromotionId, TraceContext, UserId};
    use time::macros::{date, datetime};

    fn command(kind: PromotionKind, round: i16, designated: Vec<Date>) -> StatutoryPushCommand {
        StatutoryPushCommand {
            actor: UserId::new(),
            branch_id: uuid::Uuid::new_v4(),
            target_user_id: UserId::new(),
            target_employee_id: uuid::Uuid::new_v4(),
            target_name: "홍길동".to_owned(),
            kind,
            round,
            track: PromotionTrack::Annual,
            leave_period_end: date!(2026 - 12 - 31),
            designated_dates: designated,
            trace: TraceContext::generate(),
            occurred_at: datetime!(2026-10-31 10:00:00 +9),
        }
    }

    #[test]
    fn the_refusal_notice_never_announces_that_the_pay_obligation_is_extinguished() {
        let designated = vec![date!(2026 - 12 - 23)];
        let (title, body) = notice_body(
            &command(PromotionKind::Refusal, 2, Vec::new()),
            2,
            "13.5",
            &designated,
        );
        assert_eq!(title, "노무수령거부 통지");
        let text = body["paragraphs"].to_string();
        assert!(!text.contains("소멸함"), "{text}");
        assert!(!text.contains("의무가 소멸"), "{text}");
        assert!(text.contains("2019다279283"), "{text}");
        assert_eq!(body["designated_dates"], serde_json::json!(["2026-12-23"]));
    }

    #[test]
    fn a_round_two_notice_states_the_designated_dates_it_claims_to_designate() {
        let designated = vec![date!(2026 - 12 - 23), date!(2026 - 12 - 24)];
        let (title, body) = notice_body(
            &command(PromotionKind::Promotion, 2, designated.clone()),
            2,
            "13.5",
            &designated,
        );
        assert_eq!(title, "연차 사용 촉진 통지 (2차 사용 시기 지정)");
        let text = body["paragraphs"].to_string();
        assert!(text.contains("2026-12-23, 2026-12-24"), "{text}");
        assert_eq!(body["unused_days"], serde_json::json!("13.5"));
        assert!(text.contains("13.5일 중"), "{text}");
        assert!(!text.contains("13.5일의 사용 시기"), "{text}");
        assert_eq!(
            body["legal_basis"],
            serde_json::json!("근로기준법 제61조제1항제2호")
        );
    }

    #[test]
    fn a_round_one_notice_states_the_unused_day_count_and_the_ten_day_reply_duty() {
        let (title, body) = notice_body(
            &command(PromotionKind::Promotion, 1, Vec::new()),
            1,
            "13.5",
            &[],
        );
        assert_eq!(title, "연차 사용 촉진 통지 (1차 촉구)");
        let text = body["paragraphs"].to_string();
        assert!(text.contains("13.5일"), "{text}");
        assert!(text.contains("10일 이내"), "{text}");
        assert!(text.contains("2026-12-31"), "{text}");
    }

    #[test]
    fn designated_dates_survive_the_notice_payload_round_trip() {
        let designated = vec![date!(2026 - 12 - 23), date!(2026 - 12 - 24)];
        let (_, body) = notice_body(
            &command(PromotionKind::Promotion, 2, designated.clone()),
            2,
            "13.5",
            &designated,
        );
        assert_eq!(recorded_designated_dates(&body).unwrap(), designated);
        assert!(
            recorded_designated_dates(&serde_json::json!({}))
                .unwrap()
                .is_empty()
        );
        assert!(
            recorded_designated_dates(&serde_json::json!({"designated_dates": ["not-a-date"]}))
                .is_err()
        );
    }

    #[test]
    fn the_period_tag_separates_two_leave_years_on_the_same_employee() {
        let employee = uuid::Uuid::new_v4();
        let this_year = promotion_dedup_key(
            "promotion",
            employee,
            1,
            &period_tag(PromotionTrack::Annual, date!(2026 - 12 - 31)),
        );
        let next_year = promotion_dedup_key(
            "promotion",
            employee,
            1,
            &period_tag(PromotionTrack::Annual, date!(2027 - 12 - 31)),
        );
        assert_ne!(this_year, next_year);
        let record = PromotionRecord {
            id: LeavePromotionId::new(),
            inbox_doc_id: uuid::Uuid::new_v4(),
            served_on: date!(2026 - 07 - 01),
            source_id: Some(this_year.clone()),
            payload: serde_json::json!({}),
        };
        assert!(ensure_same_period(&record, &this_year, "round 1").is_ok());
        assert!(ensure_same_period(&record, &next_year, "round 1").is_err());
    }
}
