pub(super) mod account_binding;
pub(super) mod audit_personnel;
pub(super) mod entity_corrections;
pub(super) mod grants;
pub(super) mod hr_exit;
pub(super) mod hr_followups;
pub(super) mod hr_insurance;
pub(super) mod hr_lifecycle;
pub(super) mod hr_register;
pub(super) mod hr_requests;
pub(super) mod org_change;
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

/// One row for everybody a bulk screen completes: a first import must not list each person as a task.
/// `item` is the longest-waiting person. With company the row counts them and links to their `review`:
/// one name would stand for all of them, and only an `employee` link has its access recorded.
fn one_row(
    mut item: ActionInboxSourceItem,
    review: &str,
    people: i64,
    query: &ActionInboxSourceQuery,
) -> ActionInboxSourcePage {
    if people > 1 {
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
