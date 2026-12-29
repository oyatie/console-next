// SPDX-License-Identifier: LicenseRef-Proprietary
//! OFFSET 0 keeps fresh bulk tables on correlated key lookups before ANALYZE.

#[test]
fn case_queries_keep_their_point_lookup_fences() {
    for (name, query, fences) in [
        ("open", include_str!("../src/cases/open.rs"), 3),
        ("dates", include_str!("../src/cases/dates.rs"), 6),
        (
            "applicability",
            include_str!("../src/cases/applicability.rs"),
            5,
        ),
        ("hire_facts", include_str!("../src/cases/hire_facts.rs"), 2),
    ] {
        assert_eq!(
            query.matches("OFFSET 0").count(),
            fences,
            "{name}: preserve the bulk query's correlated lookup plan"
        );
    }
}
