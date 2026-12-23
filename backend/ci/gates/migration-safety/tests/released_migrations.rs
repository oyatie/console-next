// SPDX-License-Identifier: LicenseRef-Proprietary
#[path = "support/repository.rs"]
mod support;
use support::{Repository, TestResult, output_text};

#[test]
fn a_migration_on_the_base_is_immutable() -> TestResult {
    for (change, refusal) in [
        ("edit", "was edited"),
        ("rename", "was deleted or renamed"),
        ("delete", "was deleted or renamed"),
    ] {
        let repo = Repository::new()?;
        repo.write("backend/migrations/20261022000000000_old.sql", "SELECT 1;")?;
        repo.write(
            "backend/migrations/20261024000000000_latest.sql",
            "SELECT 1;",
        )?;
        let base = repo.commit()?;
        match change {
            "edit" => repo.write("backend/migrations/20261022000000000_old.sql", "SELECT 2;")?,
            "rename" => {
                repo.git(&[
                    "mv",
                    "backend/migrations/20261022000000000_old.sql",
                    "backend/migrations/20261025000000000_old.sql",
                ])?;
            }
            _ => {
                repo.git(&[
                    "rm",
                    "--quiet",
                    "backend/migrations/20261022000000000_old.sql",
                ])?;
            }
        }
        repo.commit()?;
        let output = repo.gate(Some(&base))?;
        let message = output_text(&output);
        assert!(!output.status.success(), "{change}: {message}");
        assert!(
            message.contains("20261022000000000_old.sql") && message.contains(refusal),
            "{change}: {message}"
        );
        // A plain local run has no base to compare with, and skips the check.
        for base in [None, Some("")] {
            let output = repo.gate(base)?;
            assert!(
                output.status.success(),
                "{change}: {}",
                output_text(&output)
            );
        }
    }
    Ok(())
}

#[test]
fn a_branch_behind_its_base_answers_only_for_its_own_changes() -> TestResult {
    let repo = Repository::new()?;
    repo.write("backend/migrations/20261022000000000_old.sql", "SELECT 1;")?;
    let fork = repo.commit()?;
    repo.write(
        "backend/migrations/20261024000000000_newer.sql",
        "SELECT 1;",
    )?;
    let base = repo.commit()?;
    // A local run before merging the base: the base's newer migration is not one this branch removed.
    repo.git(&["checkout", "--quiet", "--detach", &fork])?;
    repo.write("backend/notes.txt", "unrelated")?;
    repo.commit()?;
    let output = repo.gate(Some(&base))?;
    assert!(output.status.success(), "{}", output_text(&output));
    repo.write("backend/migrations/20261022000000000_old.sql", "SELECT 2;")?;
    repo.commit()?;
    let output = repo.gate(Some(&base))?;
    let message = output_text(&output);
    assert!(!output.status.success(), "{message}");
    assert!(
        message.contains("20261022000000000_old.sql")
            && message.contains("was edited")
            && !message.contains("20261024000000000_newer.sql"),
        "{message}"
    );
    Ok(())
}

#[test]
fn a_contract_names_an_expand_already_on_the_base() -> TestResult {
    let repo = Repository::new()?;
    repo.write(
        "backend/migrations/20261022000000000_expand.sql",
        "SELECT 1;",
    )?;
    repo.write("backend/migrations/0001_legacy.sql", "SELECT 1;")?;
    let base = repo.commit()?;
    repo.write(
        "backend/migrations/20261023000000000_new_expand.sql",
        "SELECT 1;",
    )?;
    // The expand added beside it has not shipped, so its contract waits for a later change.
    repo.write(
        "backend/migrations/20261024000000000_contract.sql",
        "-- contract-of: 20261023000000000\nSELECT 1;",
    )?;
    repo.commit()?;
    let output = repo.gate(Some(&base))?;
    let message = output_text(&output);
    assert!(!output.status.success(), "{message}");
    assert!(
        message.contains("20261024000000000_contract.sql")
            && message.contains("contract-of 20261023000000000")
            && message.contains("already in production"),
        "{message}"
    );
    for expand in ["20261022000000000", "0001"] {
        repo.write(
            "backend/migrations/20261024000000000_contract.sql",
            &format!("-- contract-of: {expand}\nSELECT 1;"),
        )?;
        repo.commit()?;
        let output = repo.gate(Some(&base))?;
        assert!(
            output.status.success(),
            "{expand}: {}",
            output_text(&output)
        );
    }
    Ok(())
}

/// The class check reads the header only on a contract that alters or drops, so any other contract is refused here.
#[test]
fn a_contract_names_one_expand_by_its_version() -> TestResult {
    let repo = Repository::new()?;
    repo.write(
        "backend/migrations/20261022000000000_expand.sql",
        "SELECT 1;",
    )?;
    let base = repo.commit()?;
    for header in [
        "-- contract-of:",
        "-- contract-of: the expand",
        "-- contract-of: +20261022000000000",
        "-- contract-of: 20261022000000000\n-- contract-of: 20261022000000000",
        "-- contract-of: 20261022000000000\n-- contract-of: 20261023000000000",
    ] {
        repo.write(
            "backend/migrations/20261024000000000_contract.sql",
            &format!("{header}\nSELECT 1;"),
        )?;
        repo.commit()?;
        let output = repo.gate(Some(&base))?;
        let message = output_text(&output);
        assert!(!output.status.success(), "{header}: {message}");
        assert!(
            message.contains(
                "20261024000000000_contract.sql: declare one -- contract-of: <expand version>"
            ),
            "{header}: {message}"
        );
    }
    Ok(())
}
