// SPDX-License-Identifier: LicenseRef-Proprietary

/// What people call the run: its pay group and month. A run brought in from outside has no group
/// and keeps its own label; one made here carries its id as the label, which names nothing.
#[macro_export]
macro_rules! run_name {
    ($run:literal) => {
        concat!(
            "COALESCE((SELECT g.name || ' · ' || to_char(",
            $run,
            ".attribution_month, 'YYYY-MM') FROM pay_groups g WHERE g.org_id = ",
            $run,
            ".org_id AND g.id = ",
            $run,
            ".pay_group_id), ",
            $run,
            ".source_label)"
        )
    };
}
