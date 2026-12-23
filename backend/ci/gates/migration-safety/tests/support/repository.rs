// SPDX-License-Identifier: LicenseRef-Proprietary
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

pub type TestResult = Result<(), Box<dyn std::error::Error>>;

pub struct Repository(PathBuf);

impl Repository {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "migration-order-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("backend/migrations"))?;
        let repo = Self(root);
        repo.git(&["init", "--quiet"])?;
        repo.git(&["config", "user.name", "Jason Lee"])?;
        repo.git(&[
            "config",
            "user.email",
            "56489493+jason931225@users.noreply.github.com",
        ])?;
        Ok(repo)
    }

    pub fn git(&self, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.0)
            .output()?;
        assert!(output.status.success(), "{}", output_text(&output));
        Ok(String::from_utf8(output.stdout)?.trim().into())
    }

    pub fn write(&self, file: &str, sql: &str) -> TestResult {
        let file = self.0.join(file);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(file, sql)?;
        Ok(())
    }

    pub fn commit(&self) -> Result<String, Box<dyn std::error::Error>> {
        self.git(&["add", "."])?;
        self.git(&["commit", "--quiet", "-m", "test: migration fixture"])?;
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn gate(&self, base: Option<&str>) -> Result<Output, std::io::Error> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_console-gate-migration-safety"));
        command.current_dir(self.0.join("backend"));
        command.env_remove("MIGRATION_BASE");
        if let Some(base) = base {
            command.env("MIGRATION_BASE", base);
        }
        command.output()
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
