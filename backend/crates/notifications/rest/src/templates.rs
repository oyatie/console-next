// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::http::HeaderMap;
use console_notifications_application::NotificationSummary;
use console_platform_request_context::error_i18n::prefers_korean;

pub(super) fn localize(notice: &mut NotificationSummary, headers: &HeaderMap) {
    if let Some(text) = localized(&notice.category, &notice.text, prefers_korean(headers)) {
        notice.text = text;
    }
}

fn localized(category: &str, body: &str, korean: bool) -> Option<String> {
    match category {
        "org_change.sole_holder" => Some(render(body, korean).to_owned()),
        // The body is the reason, in the words of whoever withdrew the change.
        "org_change.withdrawn" if korean => {
            Some(format!("상신한 조직 변경이 회수되었습니다. 사유: {body}"))
        }
        "org_change.withdrawn" => Some(format!(
            "Your submitted organization change was withdrawn. Reason: {body}"
        )),
        _ => None,
    }
}

fn render(key: &str, korean: bool) -> &str {
    match (key, korean) {
        ("org_change.sole_holder.recorded.v1", true) => {
            "단독 권한 보유자가 본인 확인 후 조직 변경의 결재 단계를 승인했습니다. 사후 검토가 필요합니다."
        }
        ("org_change.sole_holder.recorded.v1", false) => {
            "The sole permission holder verified their identity and approved an organization change step. A follow-up review is required."
        }
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sole_holder_template_has_both_locales_and_preserves_other_bodies() {
        assert!(render("org_change.sole_holder.recorded.v1", true).contains("사후 검토"));
        assert!(render("org_change.sole_holder.recorded.v1", false).contains("follow-up review"));
        assert_eq!(render("Existing notice", true), "Existing notice");
    }

    #[test]
    fn a_withdrawn_change_tells_its_drafter_why_in_both_locales() {
        let notice = |korean| localized("org_change.withdrawn", "Unit merged", korean);
        assert_eq!(
            notice(true).as_deref(),
            Some("상신한 조직 변경이 회수되었습니다. 사유: Unit merged")
        );
        assert_eq!(
            notice(false).as_deref(),
            Some("Your submitted organization change was withdrawn. Reason: Unit merged")
        );
        assert_eq!(localized("leave", "Approved", true), None);
    }
}
