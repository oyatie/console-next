// SPDX-License-Identifier: LicenseRef-Proprietary
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command};

#[derive(Debug)]
pub(super) enum TimestampError {
    Invalid,
    Unavailable,
}

pub(super) struct VerifiedTimestamp {
    pub generated: time::OffsetDateTime,
    pub serial: String,
    pub anchors_sha256: String,
}

const BUNDLED: &str = "/app/console-verify-timestamp";

pub(super) enum Verifier {
    Bundled,
    OpenSsl(PathBuf),
}

impl Verifier {
    pub(super) fn configured() -> Option<Self> {
        let path = match std::env::var_os("CONSOLE_EVIDENCE_OPENSSL_BIN") {
            Some(override_path) => PathBuf::from(override_path),
            None if Path::new(BUNDLED).is_file() => return Some(Self::Bundled),
            None => PathBuf::from("/usr/bin/openssl"),
        };
        (path.is_absolute() && path.is_file()).then_some(Self::OpenSsl(path))
    }
}

/// Verify the signed RFC 3161 token using only the deployment's TSA anchors.
/// The client supplies DER token bytes and the service hashes the original.
pub(super) async fn verify(
    verifier: &Verifier,
    anchors: &Path,
    token: &[u8],
    sha256: &str,
) -> Result<VerifiedTimestamp, TimestampError> {
    if !anchors.is_absolute() || !anchors.is_file() {
        return Err(TimestampError::Unavailable);
    }
    let roots = std::fs::read(anchors).map_err(|_| TimestampError::Unavailable)?;
    let text = match verifier {
        Verifier::Bundled => {
            let mut cmd = Command::new(BUNDLED);
            cmd.arg(anchors).arg(sha256);
            run(cmd, token).await?
        }
        Verifier::OpenSsl(path) => verify_with_cli(path, anchors, token, sha256).await?,
    };
    let text = std::str::from_utf8(&text).map_err(|_| TimestampError::Invalid)?;
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(TimestampError::Invalid)
    };
    if field("Hash Algorithm:")? != "sha256" {
        return Err(TimestampError::Invalid);
    }
    let raw = field("Time stamp:")?
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let basic = time::macros::format_description!(
        "[month repr:short] [day padding:none] [hour]:[minute]:[second] [year] GMT"
    );
    let precise = time::macros::format_description!(
        "[month repr:short] [day padding:none] [hour]:[minute]:[second].[subsecond] [year] GMT"
    );
    let generated = time::PrimitiveDateTime::parse(&raw, basic)
        .or_else(|_| time::PrimitiveDateTime::parse(&raw, precise))
        .map_err(|_| TimestampError::Invalid)?
        .assume_utc();
    if generated > time::OffsetDateTime::now_utc() {
        return Err(TimestampError::Invalid);
    }
    let after = std::fs::read(anchors).map_err(|_| TimestampError::Unavailable)?;
    if after != roots {
        return Err(TimestampError::Unavailable);
    }
    Ok(VerifiedTimestamp {
        generated,
        serial: field("Serial number:")?.into(),
        anchors_sha256: super::digest(&roots),
    })
}

async fn verify_with_cli(
    openssl: &Path,
    anchors: &Path,
    token: &[u8],
    sha256: &str,
) -> Result<Vec<u8>, TimestampError> {
    let mut signature = Command::new(openssl);
    signature
        .args([
            "ts",
            "-verify",
            "-token_in",
            "-in",
            "/dev/stdin",
            "-digest",
            sha256,
            "-auth_level",
            "2",
            "-CAfile",
        ])
        .arg(anchors);
    run(signature, token).await?;

    // OpenSSL's -digest accepts a precomputed imprint. Verify its algorithm as
    // well, since multiple hash algorithms produce 32-byte outputs.
    let mut inspect = Command::new(openssl);
    inspect.args(["ts", "-reply", "-token_in", "-in", "/dev/stdin", "-text"]);
    run(inspect, token).await
}

async fn run(mut cmd: Command, token: &[u8]) -> Result<Vec<u8>, TimestampError> {
    let mut child = cmd
        .env_clear()
        .env("LC_ALL", "C")
        .env("OPENSSL_CONF", "/dev/null")
        .env("SSL_CERT_FILE", "/dev/null")
        .env("SSL_CERT_DIR", "/dev/null")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| TimestampError::Unavailable)?;
    let mut stdin = child.stdin.take().ok_or(TimestampError::Unavailable)?;
    tokio::time::timeout(Duration::from_secs(5), async {
        let (write, result) = tokio::join!(
            async move { stdin.write_all(token).await },
            child.wait_with_output()
        );
        let output = result.map_err(|_| TimestampError::Unavailable)?;
        if !output.status.success() {
            return Err(TimestampError::Invalid);
        }
        write.map_err(|_| TimestampError::Unavailable)?;
        Ok(output.stdout)
    })
    .await
    .map_err(|_| TimestampError::Unavailable)?
}
