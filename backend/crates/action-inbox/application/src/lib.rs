//! Source-neutral action inbox application boundary.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod attention;
pub mod decision;
pub mod done;
pub use attention::{Attention, AttentionCount};
mod projection;
use projection::project_item;
pub use projection::urgency;
mod complete;
pub use complete::list_complete_action_inbox;
mod filter;
mod fold;
pub use filter::{InboxFilter, list_filtered_action_inbox};
mod cursor;
pub use cursor::{ActionInboxCursor, ActionInboxPosition, encode_cursor, parse_cursor};
mod namespaced_id;
mod rank;
use rank::{compare_items, item_after_cursor};
pub use rank::{compare_key, page_source_items};
mod source;
pub use source::ActionInboxSource;
mod snooze;
pub use snooze::{
    DueBasis, Snooze, SnoozeBlock, SnoozeFacts, SnoozeMode, SnoozePreset, SnoozeRefusal,
    SnoozedPort, Snoozes, kst_date, presets,
};

use std::future::Future;
use std::pin::Pin;

use console_kernel_core::KernelError;
use serde::Serialize;
use time::OffsetDateTime;

pub const DEFAULT_PAGE_LIMIT: usize = 100;
pub const MAX_PAGE_LIMIT: usize = 200;
/// Workbench needs the complete, priority-sortable action set rather than an
/// bounded deadline prefix. Bound the composition read to avoid
/// converting a single dashboard request into an unbounded source scan.
pub const MAX_COMPLETE_ITEMS: usize = 1_000;
const MAX_COMPLETE_PAGES: usize = MAX_COMPLETE_ITEMS / MAX_PAGE_LIMIT;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListActionInboxQuery {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionInboxSourceQuery {
    pub filter: InboxFilter,
    pub require_exact_total: bool,
    pub now: OffsetDateTime,
    pub as_of: OffsetDateTime,
    pub after: Option<ActionInboxPosition>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionInboxLink {
    pub kind: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionInboxSourceItem {
    pub context: Option<serde_json::Value>,
    pub due_basis: Option<DueBasis>,
    pub id: String,
    pub kind: String,
    pub ref_code: String,
    pub title: String,
    pub site: Option<String>,
    pub who: Option<String>,
    pub due: Option<OffsetDateTime>,
    pub submitted: Option<OffsetDateTime>,
    pub links: Vec<ActionInboxLink>,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionInboxSourcePage {
    pub items: Vec<ActionInboxSourceItem>,
    pub total: usize,
    pub total_is_exact: bool,
    pub has_more: bool,
}

pub type ActionInboxSourceFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ActionInboxSourcePage, KernelError>> + Send + 'a>>;

/// Compile-enforced inbound dependency boundary. Implementations own source
/// visibility and persistence predicates; the use case only merges already
/// person-scoped projections.
pub trait ActionInboxSourcePort: Send + Sync {
    fn deadline_due_soon_days(&self) -> Result<i64, console_kernel_core::KernelError> {
        console_settings_domain::SettingKey::DeadlineDueSoonDays
            .def()
            .default
            .and_then(console_settings_domain::SettingValue::as_int)
            .ok_or_else(|| KernelError::internal("deadline display window unavailable"))
    }
    fn list_source_page(
        &self,
        source: ActionInboxSource,
        query: ActionInboxSourceQuery,
    ) -> ActionInboxSourceFuture<'_>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionInboxItem {
    pub age_days: i64,
    pub fold_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<serde_json::Value>,
    pub id: String,
    pub kind: String,
    pub urg: &'static str,
    #[serde(rename = "ref")]
    pub ref_code: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    #[serde(
        rename = "due",
        with = "console_kernel_core::timestamp::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub due: Option<OffsetDateTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_basis: Option<DueBasis>,
    #[serde(rename = "dueTone")]
    pub due_tone: &'static str,
    #[serde(
        with = "console_kernel_core::timestamp::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub submitted: Option<OffsetDateTime>,
    pub links: Vec<ActionInboxLink>,
    pub done: bool,
    pub lane: &'static str,
    pub days_remaining: Option<i64>,
    pub snooze: SnoozeFacts,
    #[serde(skip)]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionInboxPage {
    pub attention_filters: Vec<AttentionCount>,
    pub unavailable: Vec<ActionInboxSource>,
    pub counts: std::collections::BTreeMap<&'static str, InboxCount>,
    pub upcoming: Vec<ActionInboxItem>,
    pub items: Vec<ActionInboxItem>,
    pub total: usize,
    pub total_is_exact: bool,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InboxCount {
    pub total: usize,
    pub total_is_exact: bool,
}

#[derive(Debug)]
pub enum CompleteActionInboxError {
    Source(KernelError),
    TotalInexact,
    BudgetExceeded,
    TotalDrift,
    RepeatedCursor,
    DuplicateId,
}

pub async fn list_action_inbox(
    port: &dyn ActionInboxSourcePort,
    query: ListActionInboxQuery,
    now: OffsetDateTime,
) -> Result<ActionInboxPage, KernelError> {
    let cursor = query
        .cursor
        .as_deref()
        .map(|raw| parse_cursor(raw, now))
        .transpose()?;
    let as_of = cursor.as_ref().map_or(now, |cursor| cursor.as_of);
    let limit = query
        .limit
        .unwrap_or(DEFAULT_PAGE_LIMIT)
        .clamp(1, MAX_PAGE_LIMIT);
    let source_query = ActionInboxSourceQuery {
        filter: InboxFilter::All,
        require_exact_total: false,
        now,
        as_of,
        after: cursor.as_ref().map(|cursor| cursor.position.clone()),
        limit,
    };
    let outcomes = futures::future::join_all(ActionInboxSource::ALL.into_iter().map(|source| {
        let query = source_query.clone();
        async move { (source, port.list_source_page(source, query).await) }
    }))
    .await;
    let mut incomplete = Vec::new();
    let mut pages = Vec::new();
    let mut unavailable = Vec::new();
    for (source, outcome) in outcomes {
        match outcome {
            Ok(page) => {
                if !page.total_is_exact || page.has_more {
                    incomplete.push(source);
                }
                pages.push(page);
            }
            Err(_) => unavailable.push(source),
        }
    }
    let mut page = merge_pages(
        pages,
        now,
        as_of,
        cursor.as_ref(),
        limit,
        port.deadline_due_soon_days()?,
    );
    filter::mark_exact(&mut page, &incomplete, cursor.is_none());
    if !unavailable.is_empty() {
        page.total_is_exact = false;
        for count in &mut page.attention_filters {
            count.total_is_exact = false;
        }
        for count in page.counts.values_mut() {
            count.total_is_exact = false;
        }
    }
    page.unavailable = unavailable;
    Ok(page)
}

pub fn merge_pages(
    pages: Vec<ActionInboxSourcePage>,
    now: OffsetDateTime,
    as_of: OffsetDateTime,
    cursor: Option<&ActionInboxCursor>,
    limit: usize,
    due_soon_days: i64,
) -> ActionInboxPage {
    let total = pages
        .iter()
        .fold(0usize, |sum, page| sum.saturating_add(page.total));
    let total_is_exact = pages.iter().all(|page| page.total_is_exact);
    let source_has_more = pages.iter().any(|page| page.has_more);
    let mut items = pages
        .into_iter()
        .flat_map(|page| page.items)
        .filter(|item| item.created_at <= as_of)
        .map(|item| project_item(item, now, due_soon_days))
        .collect::<Vec<_>>();
    items.sort_by(compare_items);
    if let Some(cursor) = cursor {
        items.retain(|item| item_after_cursor(item, cursor));
    }
    let mut upcoming: Vec<_> = items
        .iter()
        .filter(|i| i.lane == "scheduled")
        .cloned()
        .collect();
    upcoming.sort_by_key(|i| i.due);
    upcoming.truncate(3);
    let counts = filter::counts(
        &items,
        cursor.is_none() && total_is_exact && !source_has_more,
    );
    let mut attention_filters = attention::counts(
        &items,
        cursor.is_none() && total_is_exact && !source_has_more,
    );
    attention_filters[0].total = total;
    attention_filters[0].total_is_exact = total_is_exact;
    let has_merged_more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = (has_merged_more || source_has_more)
        .then(|| {
            items.last().map(|item| {
                encode_cursor(
                    as_of,
                    &ActionInboxPosition {
                        created_at: item.created_at,
                        due: item.due,
                        id: item.id.clone(),
                    },
                )
            })
        })
        .flatten();
    ActionInboxPage {
        attention_filters,
        unavailable: Vec::new(),
        counts,
        upcoming,
        items,
        total,
        total_is_exact,
        next_cursor,
    }
}

/// Normalize the historic alias before it reaches clients.
#[must_use]
pub fn canonical_action_link_kind(kind: &str) -> &str {
    if kind == "workflow_run" {
        "approval_run"
    } else {
        kind
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    #[cfg(test)]
    use time::Duration;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;

    #[test]
    fn corrections_project_requester_waiting_separately_from_actions() {
        let now = OffsetDateTime::UNIX_EPOCH;
        for (kind, lane) in [
            ("identifier_correction_waiting", "waiting"),
            ("identifier_correction_decide", "turn"),
            ("identifier_correction_apply", "turn"),
            ("identifier_correction_review", "turn"),
        ] {
            let mut source = item("identifier_correction", 1, now);
            source.kind = kind.into();
            assert_eq!(
                project_item(
                    source,
                    now,
                    console_settings_domain::SettingKey::DeadlineDueSoonDays
                        .def()
                        .default
                        .unwrap()
                        .as_int()
                        .unwrap()
                )
                .lane,
                lane
            );
        }
    }

    /// The assignee owes the request; the requester only follows it, open or sent back.
    #[test]
    fn a_to_do_request_is_the_assignees_turn_and_the_requesters_wait() {
        let now = OffsetDateTime::UNIX_EPOCH;
        for (kind, lane) in [("todo_assigned", "turn"), ("todo_requested", "waiting")] {
            let mut source = item("todo_assigned", 1, now);
            source.kind = kind.into();
            source.due = Some(now);
            let item = project_item(source, now, 7);
            assert_eq!(item.lane, lane, "{kind}");
            if lane == "waiting" {
                assert_eq!(item.due_tone, "neutral", "a wait is never a deadline alarm");
            }
        }
    }

    #[test]
    fn all_sources_are_payroll_and_governance_inclusive() {
        assert_eq!(
            ActionInboxSource::ALL,
            [
                ActionInboxSource::Workflow,
                ActionInboxSource::Dispatch,
                ActionInboxSource::Support,
                ActionInboxSource::WorkOrder,
                ActionInboxSource::Payroll,
                ActionInboxSource::Governance,
                ActionInboxSource::EntityCorrections,
                ActionInboxSource::RegistrationChecks,
                ActionInboxSource::OrgChange,
                ActionInboxSource::HrExit,
                ActionInboxSource::HrLifecycle,
                ActionInboxSource::HrRequests,
                ActionInboxSource::HrRegister,
                ActionInboxSource::HrInsurance,
                ActionInboxSource::HrIdentity,
                ActionInboxSource::HrUnplaced,
                ActionInboxSource::HrContract,
                ActionInboxSource::HrContractPay,
                ActionInboxSource::HrResidence,
                ActionInboxSource::PeriodUnlock,
                ActionInboxSource::Setup,
                ActionInboxSource::GrantNotice,
                ActionInboxSource::SupportAccess,
                ActionInboxSource::PrivacyRequests,
                ActionInboxSource::AccountBindingReview,
                ActionInboxSource::Leave,
                ActionInboxSource::SoleHolderReview,
                ActionInboxSource::AccessMoves,
                ActionInboxSource::PlannedSettings,
                ActionInboxSource::LostPhone,
                ActionInboxSource::LoginCodeFailed,
                ActionInboxSource::TodoAssigned,
                ActionInboxSource::TodoRequested,
            ]
        );
        for source in ActionInboxSource::ALL {
            let encoded = encode_cursor(
                OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
                &ActionInboxPosition {
                    created_at: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
                    due: Some(OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()),
                    id: format!("{}:{}", namespaced_kind(source), Uuid::from_u128(1)),
                },
            );
            assert!(
                parse_cursor(
                    &encoded,
                    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
                )
                .is_ok(),
                "{source:?} cursor must round-trip"
            );
            assert_eq!(
                namespaced_id::source_of(encoded.rsplit('~').next().unwrap()),
                Some(source),
                "an id names the source that issued it"
            );
        }
    }

    #[test]
    fn cursor_round_trips_and_rejects_invalid_or_future_boundaries() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let position = ActionInboxPosition {
            created_at: as_of,
            due: Some(as_of - Duration::seconds(5)),
            id: format!("work:{}", Uuid::from_u128(7)),
        };
        let encoded = encode_cursor(as_of, &position);
        assert_eq!(
            parse_cursor(&encoded, as_of).unwrap(),
            ActionInboxCursor { as_of, position }
        );
        assert!(parse_cursor("garbage", as_of).is_err());
        for due in [None, Some(as_of + Duration::DAY)] {
            let position = ActionInboxPosition {
                due,
                created_at: as_of,
                id: format!("work:{}", Uuid::from_u128(7)),
            };
            assert_eq!(
                parse_cursor(&encode_cursor(as_of, &position), as_of)
                    .unwrap()
                    .position,
                position
            );
        }
        assert!(
            parse_cursor(
                &format!(
                    "{}~{}~work:{}",
                    as_of.unix_timestamp_nanos(),
                    as_of.unix_timestamp_nanos(),
                    Uuid::from_u128(7)
                ),
                as_of
            )
            .is_err()
        );
        assert!(
            parse_cursor(
                &format!(
                    "v2~{}~{}~work:{}",
                    (as_of + Duration::SECOND).unix_timestamp_nanos(),
                    as_of.unix_timestamp_nanos(),
                    Uuid::from_u128(7)
                ),
                as_of,
            )
            .is_err()
        );
        assert!(
            parse_cursor(
                &format!(
                    "v2~{}~{}~unknown:{}",
                    as_of.unix_timestamp_nanos(),
                    as_of.unix_timestamp_nanos(),
                    Uuid::from_u128(7)
                ),
                as_of,
            )
            .is_err()
        );
    }

    #[test]
    fn merge_orders_by_deadline_then_namespaced_id() {
        let at = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let later = at + Duration::SECOND;
        let page = merge_pages(
            vec![
                source_page(
                    vec![item("work", 2, later), item("work", 1, at)],
                    2,
                    true,
                    false,
                ),
                source_page(vec![item("approval", 3, at)], 1, true, false),
            ],
            at + Duration::seconds(2),
            at + Duration::seconds(2),
            None,
            10,
            console_settings_domain::SettingKey::DeadlineDueSoonDays
                .def()
                .default
                .unwrap()
                .as_int()
                .unwrap(),
        );
        assert_eq!(
            page.items
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                format!("approval:{}", Uuid::from_u128(3)),
                format!("work:{}", Uuid::from_u128(1)),
                format!("work:{}", Uuid::from_u128(2)),
            ]
        );
    }

    #[test]
    fn merge_sums_source_totals_preserves_inexactness_and_pages_without_duplicates() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let pages = vec![
            source_page(
                vec![
                    item("work", 1, as_of - Duration::seconds(2)),
                    item("work", 3, as_of),
                ],
                8,
                true,
                true,
            ),
            source_page(
                vec![item("approval", 2, as_of - Duration::SECOND)],
                5,
                false,
                false,
            ),
        ];
        let first = merge_pages(
            pages.clone(),
            as_of,
            as_of,
            None,
            2,
            console_settings_domain::SettingKey::DeadlineDueSoonDays
                .def()
                .default
                .unwrap()
                .as_int()
                .unwrap(),
        );
        assert_eq!(first.total, 13);
        assert!(!first.total_is_exact);
        assert_eq!(first.items.len(), 2);
        let cursor = parse_cursor(first.next_cursor.as_deref().unwrap(), as_of).unwrap();
        let second_pages = pages
            .into_iter()
            .map(|mut page| {
                page.has_more = false;
                page
            })
            .collect();
        let second = merge_pages(
            second_pages,
            as_of,
            as_of,
            Some(&cursor),
            2,
            console_settings_domain::SettingKey::DeadlineDueSoonDays
                .def()
                .default
                .unwrap()
                .as_int()
                .unwrap(),
        );
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].id, format!("work:{}", Uuid::from_u128(3)));
        assert!(second.next_cursor.is_none());
    }

    #[test]
    fn deadline_order_spans_pages_and_fold_identity_uses_subject_case_and_optional_filing_group() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let mut items = (1..=2_000)
            .map(|id| item("work", id, now - Duration::DAY))
            .collect::<Vec<_>>();
        items.push(ActionInboxSourceItem {
            due_basis: None,
            due: Some(now),
            ..item("work", 2_001, now)
        });
        let query = ActionInboxSourceQuery {
            filter: InboxFilter::All,
            require_exact_total: false,
            now,
            as_of: now,
            after: None,
            limit: 100,
        };
        let (first, has_more) = page_source_items(items.clone(), &query);
        assert!(has_more);
        assert_eq!(first[0].id, format!("work:{}", Uuid::from_u128(2_001)));
        let cursor = ActionInboxPosition {
            created_at: first.last().unwrap().created_at,
            due: first.last().unwrap().due,
            id: first.last().unwrap().id.clone(),
        };
        let (second, _) = page_source_items(
            items,
            &ActionInboxSourceQuery {
                after: Some(cursor),
                ..query
            },
        );
        assert!(second.iter().all(|i| i.due.is_none()));
        assert!(!second.iter().any(|i| first.iter().any(|f| f.id == i.id)));
        let case = |id| {
            project_item(
                ActionInboxSourceItem {
                    due_basis: None,
                    links: vec![ActionInboxLink {
                        kind: "employee".into(),
                        id: "person".into(),
                        label: None,
                    }],
                    ..item("hr_lifecycle", id, now)
                },
                now,
                console_settings_domain::SettingKey::DeadlineDueSoonDays
                    .def()
                    .default
                    .unwrap()
                    .as_int()
                    .unwrap(),
            )
        };
        assert_ne!(case(1).fold_key, case(2).fold_key);
        let filing = |group: Option<&str>| {
            project_item(
                ActionInboxSourceItem {
                    due_basis: None,
                    context: Some(
                        serde_json::json!({"insurance":{"kind":"ACQUIRE", "employee_id":"person", "case_id":"case", "group_id":group}}),
                    ),
                    ..item("insurance_filing", 1, now)
                },
                now,
                console_settings_domain::SettingKey::DeadlineDueSoonDays
                    .def()
                    .default
                    .unwrap()
                    .as_int()
                    .unwrap(),
            )
        };
        assert_eq!(
            filing(None).fold_key,
            serde_json::json!(["insurance_filing:ACQUIRE", "person", "case"]).to_string()
        );
        assert_eq!(
            filing(Some("group")).fold_key,
            serde_json::json!(["insurance_filing:ACQUIRE", "person", "group"]).to_string()
        );
    }

    #[test]
    fn urgency_and_wire_projection_preserve_the_existing_rest_shape() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let page = merge_pages(
            vec![source_page(
                vec![ActionInboxSourceItem {
                    due_basis: None,
                    due: Some(now + Duration::HOUR),
                    ..item("work", 9, now)
                }],
                1,
                true,
                false,
            )],
            now,
            now,
            None,
            10,
            console_settings_domain::SettingKey::DeadlineDueSoonDays
                .def()
                .default
                .unwrap()
                .as_int()
                .unwrap(),
        );
        assert_eq!(page.items[0].urg, "today");
        assert_eq!(page.items[0].due_tone, "warn");
        let json = serde_json::to_value(page).unwrap();
        let row = &json["items"][0];
        assert_eq!(row["ref"], "REF-9");
        assert_eq!(row["dueTone"], "warn");
        assert!(row.get("created_at").is_none());
        assert!(row.get("site").is_none());
        assert_eq!(json["total_is_exact"], true);
        assert!(json.get("next_cursor").is_some());
    }

    #[test]
    fn complete_traversal_collects_every_deadline_page_for_priority_consumers() {
        const ITEM_COUNT: usize = 421;
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let source = FakeActionInboxSource::new(
            (1..=ITEM_COUNT)
                .map(|index| {
                    let source = ActionInboxSource::ALL[(index - 1) % ActionInboxSource::ALL.len()];
                    (
                        source,
                        item(
                            namespaced_kind(source),
                            index as u128,
                            as_of - Duration::seconds((ITEM_COUNT - index + 1) as i64),
                        ),
                    )
                })
                .collect(),
        );

        let page = run_ready(list_complete_action_inbox(&source, as_of)).unwrap();

        assert_eq!(page.total, ITEM_COUNT);
        assert!(page.total_is_exact);
        assert!(page.next_cursor.is_none());
        assert_eq!(page.items.len(), ITEM_COUNT);
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<HashSet<_>>()
                .len(),
            ITEM_COUNT
        );
        assert_eq!(
            source.queries.lock().unwrap().len(),
            3 * ActionInboxSource::ALL.len(),
            "421 rows must use the bounded 200-row source pages"
        );
    }

    #[test]
    fn complete_traversal_fails_closed_when_a_total_is_not_exact() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let source = FakeActionInboxSource::new(vec![(
            ActionInboxSource::WorkOrder,
            item("work", 1, as_of - Duration::SECOND),
        )])
        .with_metadata(None, false);

        assert!(matches!(
            run_ready(list_complete_action_inbox(&source, as_of)),
            Err(CompleteActionInboxError::TotalInexact)
        ));
    }

    #[test]
    fn complete_traversal_fails_closed_when_a_source_repeats_an_item_id() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let first = item("work", 1, as_of - Duration::seconds(2));
        let repeated = ActionInboxSourceItem {
            due_basis: None,
            created_at: as_of - Duration::SECOND,
            ..first.clone()
        };
        let source = FakeActionInboxSource::new(vec![
            (ActionInboxSource::WorkOrder, first),
            (ActionInboxSource::WorkOrder, repeated),
        ]);

        assert!(matches!(
            run_ready(list_complete_action_inbox(&source, as_of)),
            Err(CompleteActionInboxError::DuplicateId)
        ));
    }

    #[test]
    fn complete_traversal_fails_closed_when_the_exact_total_drifts_between_pages() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let source = FakeActionInboxSource::new(
            (1..=MAX_PAGE_LIMIT + 1)
                .map(|id| {
                    (
                        ActionInboxSource::WorkOrder,
                        item("work", id as u128, as_of - Duration::seconds(id as i64)),
                    )
                })
                .collect(),
        )
        .with_total_drift_after(MAX_PAGE_LIMIT);

        assert!(matches!(
            run_ready(list_complete_action_inbox(&source, as_of)),
            Err(CompleteActionInboxError::TotalDrift)
        ));
    }

    #[test]
    fn complete_traversal_fails_closed_when_the_snapshot_exceeds_its_budget() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let source = FakeActionInboxSource::new(
            (1..=MAX_COMPLETE_ITEMS + 1)
                .map(|id| {
                    (
                        ActionInboxSource::WorkOrder,
                        item("work", id as u128, as_of - Duration::seconds(id as i64)),
                    )
                })
                .collect(),
        );

        assert!(matches!(
            run_ready(list_complete_action_inbox(&source, as_of)),
            Err(CompleteActionInboxError::BudgetExceeded)
        ));
    }

    #[test]
    fn complete_traversal_stops_before_a_sixth_short_page_when_the_page_budget_is_exhausted() {
        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let source = FakeActionInboxSource::new(
            (1..=MAX_COMPLETE_PAGES)
                .map(|id| {
                    (
                        ActionInboxSource::WorkOrder,
                        item("work", id as u128, as_of - Duration::seconds(id as i64)),
                    )
                })
                .collect(),
        )
        .with_page_size(1)
        .with_forced_has_more(ActionInboxSource::WorkOrder);

        assert!(matches!(
            run_ready(list_complete_action_inbox(&source, as_of)),
            Err(CompleteActionInboxError::BudgetExceeded)
        ));
        assert_eq!(
            source.queries.lock().unwrap().len(),
            MAX_COMPLETE_PAGES * ActionInboxSource::ALL.len(),
            "the sixth page must not be requested"
        );
    }

    #[test]
    fn complete_traversal_rejects_nonadvancing_or_repeated_cursors() {
        let mut seen_cursors = HashSet::new();

        assert!(matches!(
            complete::ensure_new_cursor(Some("cursor-1"), &mut seen_cursors, "cursor-1"),
            Err(CompleteActionInboxError::RepeatedCursor)
        ));
        assert!(complete::ensure_new_cursor(None, &mut seen_cursors, "cursor-2").is_ok());
        assert!(matches!(
            complete::ensure_new_cursor(None, &mut seen_cursors, "cursor-2"),
            Err(CompleteActionInboxError::RepeatedCursor)
        ));
    }

    #[test]
    fn list_action_inbox_pages_more_than_four_hundred_items_without_drift_or_duplicates() {
        const ITEM_COUNT: usize = 421;
        const PAGE_LIMIT: usize = 137;

        let as_of = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let source = FakeActionInboxSource::new(
            (1..=ITEM_COUNT)
                .map(|index| {
                    let source = ActionInboxSource::ALL[(index - 1) % ActionInboxSource::ALL.len()];
                    (
                        source,
                        item(
                            namespaced_kind(source),
                            index as u128,
                            as_of - Duration::seconds((ITEM_COUNT - index + 1) as i64),
                        ),
                    )
                })
                .collect(),
        );
        let mut expected = source
            .items
            .iter()
            .map(|(_, item)| item.id.clone())
            .collect::<Vec<_>>();

        expected.sort_by_key(|id| {
            source
                .items
                .iter()
                .find(|(_, item)| &item.id == id)
                .map(|(_, item)| (item.created_at, item.id.clone()))
                .unwrap()
        });
        let mut cursor = None;
        let mut collected = Vec::new();
        let mut page_count = 0usize;
        loop {
            let page = run_ready(list_action_inbox(
                &source,
                ListActionInboxQuery {
                    limit: Some(PAGE_LIMIT),
                    cursor,
                },
                as_of + Duration::hours(page_count as i64),
            ))
            .unwrap();
            assert_eq!(page.total, ITEM_COUNT);
            assert!(page.total_is_exact);
            collected.extend(page.items.into_iter().map(|item| item.id));
            page_count += 1;
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }

        assert!(page_count >= 3);
        assert_eq!(collected, expected);
        assert_eq!(collected.len(), ITEM_COUNT);
        assert_eq!(collected.iter().collect::<HashSet<_>>().len(), ITEM_COUNT);

        let queries = source.queries.lock().unwrap();
        assert_eq!(queries.len(), page_count * ActionInboxSource::ALL.len());
        for (page_index, page_queries) in queries
            .as_chunks::<{ ActionInboxSource::ALL.len() }>()
            .0
            .iter()
            .enumerate()
        {
            assert!(page_queries.iter().all(|(_, query)| query.as_of == as_of));
            if page_index == 0 {
                assert!(page_queries.iter().all(|(_, query)| query.after.is_none()));
            } else {
                let prior_page_last_id = &collected[page_index * PAGE_LIMIT - 1];
                let prior_page_last = source
                    .items
                    .iter()
                    .find(|(_, item)| &item.id == prior_page_last_id)
                    .map(|(_, item)| ActionInboxPosition {
                        created_at: item.created_at,
                        due: item.due,
                        id: item.id.clone(),
                    })
                    .unwrap();
                assert!(
                    page_queries
                        .iter()
                        .all(|(_, query)| query.after.as_ref() == Some(&prior_page_last))
                );
            }
        }
    }

    fn run_ready<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => panic!("fake source futures must be immediately ready"),
        }
    }

    struct FakeActionInboxSource {
        items: Vec<(ActionInboxSource, ActionInboxSourceItem)>,
        queries: Mutex<Vec<(ActionInboxSource, ActionInboxSourceQuery)>>,
        reported_total: Option<usize>,
        reported_total_after: Option<usize>,
        total_is_exact: bool,
        page_size: Option<usize>,
        forced_has_more_source: Option<ActionInboxSource>,
    }

    impl FakeActionInboxSource {
        fn new(items: Vec<(ActionInboxSource, ActionInboxSourceItem)>) -> Self {
            Self {
                items,
                queries: Mutex::new(Vec::new()),
                reported_total: None,
                reported_total_after: None,
                total_is_exact: true,
                page_size: None,
                forced_has_more_source: None,
            }
        }

        fn with_metadata(mut self, reported_total: Option<usize>, total_is_exact: bool) -> Self {
            self.reported_total = reported_total;
            self.total_is_exact = total_is_exact;
            self
        }

        fn with_total_drift_after(mut self, reported_total_after: usize) -> Self {
            self.reported_total_after = Some(reported_total_after);
            self
        }

        fn with_page_size(mut self, page_size: usize) -> Self {
            self.page_size = Some(page_size);
            self
        }

        fn with_forced_has_more(mut self, source: ActionInboxSource) -> Self {
            self.forced_has_more_source = Some(source);
            self
        }
    }

    impl ActionInboxSourcePort for FakeActionInboxSource {
        fn list_source_page(
            &self,
            source: ActionInboxSource,
            query: ActionInboxSourceQuery,
        ) -> ActionInboxSourceFuture<'_> {
            self.queries.lock().unwrap().push((source, query.clone()));
            let calculated_total = self
                .items
                .iter()
                .filter(|(item_source, item)| {
                    *item_source == source && item.created_at <= query.as_of
                })
                .count();
            let total = if query.after.is_some() && source == ActionInboxSource::WorkOrder {
                self.reported_total_after
                    .or(self.reported_total)
                    .unwrap_or(calculated_total)
            } else {
                self.reported_total.unwrap_or(calculated_total)
            };
            let mut matching = self
                .items
                .iter()
                .filter(|(item_source, item)| {
                    *item_source == source
                        && item.created_at <= query.as_of
                        && query.after.as_ref().is_none_or(|after| {
                            compare_key(
                                (item.due, item.created_at, &item.id),
                                (after.due, after.created_at, &after.id),
                            )
                            .is_gt()
                        })
                })
                .map(|(_, item)| item.clone())
                .collect::<Vec<_>>();
            matching.sort_by(|left, right| {
                compare_key(
                    (left.due, left.created_at, &left.id),
                    (right.due, right.created_at, &right.id),
                )
            });
            let page_size = self.page_size.unwrap_or(query.limit);
            let has_more =
                matching.len() > page_size || self.forced_has_more_source == Some(source);
            matching.truncate(page_size);
            Box::pin(async move {
                Ok(ActionInboxSourcePage {
                    items: matching,
                    total,
                    total_is_exact: self.total_is_exact,
                    has_more,
                })
            })
        }
    }

    fn source_page(
        items: Vec<ActionInboxSourceItem>,
        total: usize,
        exact: bool,
        has_more: bool,
    ) -> ActionInboxSourcePage {
        ActionInboxSourcePage {
            items,
            total,
            total_is_exact: exact,
            has_more,
        }
    }

    #[test]
    fn binding_review_contributes_to_approval_attention_without_counting_reference_notices() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let items = ["account_binding_review", "grant_notice"]
            .map(|kind| super::projection::project_item(item(kind, 1, now), now, 1));
        let counts = super::attention::counts(&items, true);
        assert_eq!(
            counts
                .iter()
                .find(|count| count.key == super::Attention::Approvals)
                .unwrap()
                .total,
            1
        );
        assert_eq!(
            counts
                .iter()
                .find(|count| count.key == super::Attention::All)
                .unwrap()
                .total,
            2
        );
    }

    fn namespaced_kind(source: ActionInboxSource) -> &'static str {
        match source {
            ActionInboxSource::Workflow => "approval",
            ActionInboxSource::Dispatch => "dispatch",
            ActionInboxSource::Support => "support",
            ActionInboxSource::WorkOrder => "work",
            ActionInboxSource::Payroll => "payroll",
            ActionInboxSource::Governance => "governance",
            ActionInboxSource::EntityCorrections => "identifier_correction",
            ActionInboxSource::RegistrationChecks => "registration_check",
            ActionInboxSource::OrgChange => "org_change",
            ActionInboxSource::HrExit => "hr_exit",
            ActionInboxSource::HrLifecycle => "hr_lifecycle",
            ActionInboxSource::HrRequests => "hr_request",
            ActionInboxSource::HrRegister => "hr_register",
            ActionInboxSource::HrIdentity => "hr_identity",
            ActionInboxSource::HrUnplaced => "hr_unplaced",
            ActionInboxSource::HrBranch => "hr_branch",
            ActionInboxSource::HrContract => "hr_contract",
            ActionInboxSource::HrContractPay => "hr_contract_pay",
            ActionInboxSource::HrResidence => "hr_residence",
            ActionInboxSource::PeriodUnlock => "period_unlock",
            ActionInboxSource::Setup => "setup_entity",
            ActionInboxSource::GrantNotice => "grant_notice",
            ActionInboxSource::SupportAccess => "support_access",
            ActionInboxSource::PrivacyRequests => "privacy_request",
            ActionInboxSource::AccountBindingReview => "account_binding_review",
            ActionInboxSource::Leave => "leave",
            ActionInboxSource::SoleHolderReview => "sole_holder_review",
            ActionInboxSource::AccessMoves => "access_move",
            ActionInboxSource::PlannedSettings => "setting_planned",
            ActionInboxSource::LostPhone => "lost_phone",
            ActionInboxSource::LoginCodeFailed => "login_code_failed",
            ActionInboxSource::HrInsurance => "insurance_filing_ACQUIRE_NPS",
            ActionInboxSource::TodoAssigned => "todo_assigned",
            ActionInboxSource::TodoRequested => "todo_requested",
        }
    }

    fn item(kind: &'static str, id: u128, created_at: OffsetDateTime) -> ActionInboxSourceItem {
        ActionInboxSourceItem {
            due_basis: None,
            context: None,
            id: format!("{kind}:{}", Uuid::from_u128(id)),
            kind: kind.to_owned(),
            ref_code: format!("REF-{id}"),
            title: format!("Item {id}"),
            site: None,
            who: None,
            due: None,
            submitted: None,
            links: Vec::new(),
            created_at,
        }
    }
}
