// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which notices are muted, in SQL.
use console_notifications_domain::mutable_categories;

/// §4-19 single chokepoint: THE one SQL predicate deciding whether a
/// `notifications` row is muted for its recipient. Reused verbatim by every
/// path that annotates or excludes on mute (list, by-object latest, counts,
/// summary, emit's realtime skip) so the routing semantics can never fork.
/// Binds against the unqualified `notifications` relation of the enclosing
/// statement (SELECT row, UPDATE/INSERT RETURNING row). A category the domain
/// does not list as mutable is never muted, whatever policy is stored.
pub(crate) const MUTED_PREDICATE_SQL: MutedPredicate = MutedPredicate;

pub(crate) struct MutedPredicate;

impl std::fmt::Display for MutedPredicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let can_mute = can_mute_sql();
        write!(
            f,
            "({can_mute} AND EXISTS (\
                SELECT 1 FROM notification_policies p \
                WHERE p.org_id = notifications.org_id \
                  AND p.user_id = notifications.recipient_user_id \
                  AND p.action = 'mute' \
                  AND (p.scope = 'all' \
                    OR (p.scope = 'category' AND p.category = notifications.category) \
                    OR (p.scope = 'object' AND p.link = notifications.link))))"
        )
    }
}

/// Whether the `notifications` row is of a category the domain lets a person mute.
pub(crate) fn can_mute_sql() -> String {
    let categories: Vec<_> = mutable_categories().map(|c| format!("'{c}'")).collect();
    format!("notifications.category IN ({})", categories.join(", "))
}
