// SPDX-License-Identifier: LicenseRef-Proprietary
//! The router state the action inbox suites run on.
use console_app::{AppConfig, AppRole, AppState, DatabaseDependency};
use sqlx::PgPool;

use super::{TEST_AUDIENCE, TEST_ISSUER};

pub(super) fn app_state(
    pool: PgPool,
    public_key_pem: String,
) -> Result<AppState, console_app::AppError> {
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        ("CONSOLE_JWT_ISSUER", TEST_ISSUER.to_owned()),
        ("CONSOLE_JWT_AUDIENCE", TEST_AUDIENCE.to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", public_key_pem),
    ])?;
    // The workbench reads here assert content, not speed: a generous source deadline keeps a busy
    // machine from reading as a source timeout. `workbench_api` proves the 750 ms deadline.
    Ok(AppState::new(config, DatabaseDependency::Postgres(pool))?
        .with_workbench_source_timeout(std::time::Duration::from_secs(20)))
}
