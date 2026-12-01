// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant support limits may only tighten the registry ceilings.
use console_kernel_core::OfficialSource;
pub const PIPA_21: OfficialSource = OfficialSource {
    authority: "National Assembly of Korea",
    title: "개인정보 보호법 제21조",
    url: "https://www.law.go.kr/lsLinkCommonInfo.do?chrClsCd=010202&lsJoLnkSeq=1029334901",
    retrieved_on: time::macros::date!(2026 - 11 - 29),
};
macro_rules! support { ([$($acc:tt)*] $($rest:tt)*) => { roster! { [$($acc)*
    SupportRequestExpiry => "support.request_expiry" = D::int(Hours, Some(1), Some(12), 12, Higher);
    SupportMaxDuration => "support.max_duration" = D::int(Hours, Some(1), Some(4), 4, Higher);
    SupportRetentionDays => "retention.support.days" = D::nonnegative_days_fact(Lower).scope_ceiling(crate::ScopeCeiling::Tenant).cited(support::PIPA_21);
    SupportRetentionTrigger => "retention.support.trigger" = D::code_fact(&["SUPPORT_CLOSED", "SUPPORT_RESOLVED"]).scope_ceiling(crate::ScopeCeiling::Tenant).cited(support::PIPA_21);
    SupportRetentionDisposition => "retention.support.disposition" = D::code_fact(&["SUPPORT_PAUSED", "SUPPORT_REDACT_CONTACT", "SUPPORT_REDACT_CONTENT", "SUPPORT_ERASE_TICKET"]).scope_ceiling(crate::ScopeCeiling::Tenant).cited(support::PIPA_21);
] $($rest)* } }; }
