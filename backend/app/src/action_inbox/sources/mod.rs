pub(super) mod access_moves;
pub(super) mod account_binding;
pub(super) mod audit_personnel;
pub(super) mod entity_corrections;
mod former_job;
pub(super) mod grants;
pub(super) mod hr_contract_pay;
pub(super) mod hr_exit;
pub(super) mod hr_followups;
pub(super) mod hr_insurance;
pub(super) mod hr_lifecycle;
pub(super) mod hr_register;
pub(super) mod hr_requests;
pub(super) mod leave;
pub(super) mod login_code_failed;
pub(super) mod lost_phone;
mod ops_handover;
pub(super) mod org_change;
pub(super) mod planned_settings;
pub(super) mod privacy_requests;
pub(super) mod registration_checks;
pub(super) mod setup;
pub(super) mod sole_holder_review;
pub(super) mod support_access;
#[cfg(feature = "todos")]
pub(super) mod todos;

use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::OrgId;

/// One row for everybody a bulk screen completes: a first import must not list each person as a task.
/// `item` is the longest-waiting person. With company the row counts them and links to their `review`:
/// one name would stand for all of them, and only an `employee` link has its access recorded. It is then the
/// company's own row, not that person's, or snoozing one person would hide everybody who joins them later.
fn one_row(
    mut item: ActionInboxSourceItem,
    review: &str,
    people: i64,
    org: OrgId,
    query: &ActionInboxSourceQuery,
) -> ActionInboxSourcePage {
    if people > 1 {
        if let Some((namespace, _)) = item.id.split_once(':') {
            item.id = format!("{namespace}:{org}");
        }
        item.title = people.to_string();
        item.links = vec![ActionInboxLink {
            kind: "people_review".to_owned(),
            id: review.to_owned(),
            label: None,
        }];
        // One person's gaps say nothing about the others'.
        if let Some(context) = item.context.as_mut().and_then(|c| c.as_object_mut()) {
            context.remove("register");
        }
    }
    let (items, has_more) = page_source_items(vec![item], query);
    ActionInboxSourcePage {
        items,
        total: 1,
        total_is_exact: true,
        has_more,
    }
}
