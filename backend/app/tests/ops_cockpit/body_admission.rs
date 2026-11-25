// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[tokio::test]
async fn ops_commands_require_json_and_reserve_its_bytes_before_decoding() -> TestResult {
    let dir = temp_bundle()?;
    let mut cfg = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", "ops".to_owned()),
        ("CONSOLE_OPS_CONFIG_DIR", dir.display().to_string()),
    ])?;
    let origin = cfg
        .ops_cockpit
        .as_ref()
        .ok_or("ops_cockpit")?
        .settings
        .origin
        .clone();
    let default_budget = cfg.request_body_memory_bytes;
    for (budget, media, expected) in [
        (
            default_budget,
            "application/octet-stream",
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
        (
            4 * 128 - 1,
            "application/json",
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (4 * 128, "application/json", StatusCode::UNAUTHORIZED),
    ] {
        cfg.request_body_memory_bytes = budget;
        let response = ops_router(&cfg)
            .await?
            .oneshot(
                Request::post("/api/ops/v1/incidents")
                    .header("origin", origin.as_str())
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", media)
                    .body(Body::from("0"))?,
            )
            .await?;
        assert_eq!(response.status(), expected, "{media} at {budget} bytes");
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
