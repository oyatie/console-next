// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::support::{Fixture, NEW_VERSION, TestResult};
use console_gate_migration_safety::{ViolationKind, check_workspace};

pub fn check(sql: &str, expand: bool) -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write(NEW_VERSION, &format!("-- migration-class: expand\n{sql}"))?;
    let result = check_workspace(&fixture.0)?;
    if expand {
        assert!(result.passed(), "{sql}: {result:?}");
    } else {
        assert!(
            result
                .violations
                .iter()
                .any(|v| v.kind == ViolationKind::MigrationClassMismatch),
            "{sql}: {result:?}"
        );
    }
    Ok(())
}

macro_rules! fixture {
    ($name:ident, $expand:expr, $sql:expr) => {
        #[test]
        fn $name() -> $crate::support::TestResult {
            $crate::expand::check($sql, $expand)
        }
    };
}
