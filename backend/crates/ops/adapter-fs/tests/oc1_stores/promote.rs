// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[test]
fn promotion_uses_complete_gates_and_the_current_spool_verdicts() -> TestResult {
    use console_ops_adapter_fs::SpoolSet;
    use console_ops_application::domain::ladders::Promotion;
    use console_ops_application::promote::PromoteService;
    use console_ops_application::snapshot::SourceKind;
    use console_ops_application::sources_status::SourceSlot;
    use console_ops_application::victoriametrics::{
        InstantSample, QUERY_FREEZE, QUERY_PREVIEW_DIGEST_INFO, QUERY_PREVIEW_RUNNING,
        VictoriaMetricsSnapshot,
    };
    use std::num::NonZeroU64;

    let tmp = Temp::new();
    let hex = "a".repeat(64);
    let digest = format!("sha256:{hex}");
    let now = OffsetDateTime::UNIX_EPOCH;
    let ctx = |person: &str| Context {
        at: now,
        operator: Operator {
            person: person.into(),
            method: "access-jwt".into(),
        },
        support_ref: "sup-1".into(),
    };
    let gate_dir = tmp.0.join(&digest);
    fs::create_dir(&gate_dir)?;
    let policy: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../../deploy/gates.json"))?;
    let passing: Vec<_> = policy["checks"]
        .as_object()
        .ok_or("missing gate policy")?
        .keys()
        .map(|name| json!({"name":name, "result":"pass"}))
        .collect();
    let write_gates = |gates: &[serde_json::Value], inputs: serde_json::Value| {
        fs::write(gate_dir.join("gates.json"),
        json!({
            "_type": "https://in-toto.io/Statement/v1",
            "predicateType": "https://cosskorea.com/attestations/console-gates/v1",
            "subject": [{"name":"registry.example/tenant/console-app","digest": {"sha256": hex}}],
            "predicate": {"inputs": inputs, "gates": gates, "runner": {"kind": "gha"}, "bake": "normal"}
        }).to_string())
    };

    let set_gates = |gates: &[serde_json::Value]| write_gates(gates, json!({}));

    let spools = SpoolSet::open_resilient(&tmp.0);
    let releases = FsReleasesStore::new(&tmp.0);
    let service = PromoteService {
        releases: Some(&releases),
        promotions: &*spools.promotions,
        feedback: &*spools.feedback,
        actions: &*spools.actions,
    };
    let mut vm = SourceSlot::new(
        "vm",
        SourceKind::VictoriaMetrics,
        "vm".into(),
        NonZeroU64::MIN,
    );
    let sample = InstantSample {
        metric: [("digest".into(), digest.clone())].into(),
        timestamp_s: 0.0,
        value: 1.0,
    };
    vm.begin_read(now);
    vm.finish_ok(VictoriaMetricsSnapshot {
        series: [
            (QUERY_PREVIEW_DIGEST_INFO.into(), vec![sample.clone()]),
            (
                QUERY_FREEZE.into(),
                vec![InstantSample {
                    value: 0.0,
                    ..sample.clone()
                }],
            ),
            (QUERY_PREVIEW_RUNNING.into(), vec![sample]),
        ]
        .into(),
        targets: vec![],
    });
    let state = || {
        service
            .build_view(&vm, now)
            .map(|v| v.state.value().cloned())
            .map_err(|e| format!("{e:?}"))
    };
    let sign = |operator, verdict| {
        service
            .signoff(&digest, verdict, "reviewed", &ctx(operator))
            .map_err(|e| format!("{e:?}"))
    };
    let feedback = |disposition| {
        service
            .triage_feedback(
                "feedback-1",
                &digest,
                "P1",
                disposition,
                "triage",
                &ctx("op-a"),
            )
            .map_err(|e| format!("{e:?}"))
    };

    set_gates(&passing)?;
    assert_eq!(state()?, Some(Promotion::Watching));
    sign("op-a", "ready")?;
    assert_eq!(state()?, Some(Promotion::Ready));

    let mut without_scan = passing.clone();
    let scan = without_scan
        .iter()
        .position(|gate| gate["name"] == "codeql")
        .ok_or("promotion policy must require CodeQL")?;
    without_scan.remove(scan);
    set_gates(&without_scan)?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    for result in ["fail", "skip"] {
        let mut incomplete = passing.clone();
        incomplete[scan]["result"] = json!(result);
        set_gates(&incomplete)?;
        assert_eq!(state()?, Some(Promotion::Blocked));
    }

    let mut failed = passing.clone();
    failed[0]["result"] = json!("fail");
    set_gates(&failed)?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    let mut host = passing.clone();
    host.extend([
        json!({"name":"candidate","result":"pass"}),
        json!({"name":"rehearse","result":"pass"}),
        json!({"name":"repro","result":"skip"}),
    ]);
    write_gates(&host, json!({"infra": "infra-commit"}))?;
    assert_eq!(state()?, Some(Promotion::Ready));
    let mut host_without_scan = host.clone();
    host_without_scan.remove(scan);
    write_gates(&host_without_scan, json!({"infra": "infra-commit"}))?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    host[passing.len() + 1]["result"] = json!("skip");
    write_gates(&host, json!({"infra": "infra-commit"}))?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    set_gates(&passing[1..])?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    let mut duplicate = passing.clone();
    duplicate[0] = passing[1].clone();
    set_gates(&duplicate)?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    set_gates(&passing)?;

    sign("op-a", "blocked")?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    sign("op-b", "ready")?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    sign("op-a", "ready")?;
    assert_eq!(state()?, Some(Promotion::Ready));

    feedback("open")?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    feedback("resolved")?;
    assert_eq!(state()?, Some(Promotion::Ready));
    feedback("open")?;
    assert_eq!(state()?, Some(Promotion::Blocked));
    Ok(())
}

#[test]
fn production_requires_a_matching_admission_and_all_first_attempt_suites() -> TestResult {
    let tmp = Temp::new();
    let digest = format!("sha256:{}", "a".repeat(64));
    let dir = tmp.0.join(&digest);
    fs::create_dir_all(&dir)?;
    let store = FsReleasesStore::new(&tmp.0);
    let revision = "c".repeat(40);
    let artifact = "b".repeat(64);
    let repo = "ghcr.io/oyatie/console-next/console";
    let image = format!("{repo}@{digest}");
    let admission = json!({"image":image,"artifact":format!("oci://{repo}-deploy@sha256:{artifact}"),
        "revision":revision,"bake":"normal"});
    let gates = [
        "api-compat",
        "code-gates",
        "codeql",
        "db-tests",
        "e2e-live",
        "route-load",
        "sbom",
        "scan",
        "smoke",
    ]
    .map(|name| json!({"name":name,"result":"pass"}));
    let suites = ["db-tests.yml", "e2e-live.yml", "route-load.yml"]
        .map(|workflow| json!({"workflow":workflow,"id":123,"run_attempt":1}));
    let statement = json!({
        "_type":"https://in-toto.io/Statement/v1",
        "predicateType":"https://cosskorea.com/attestations/console-gates/v1",
        "subject":[{"name":format!("{repo}-deploy"),"digest":{"sha256":artifact}}],
        "predicate":{"inputs":{"backend":revision,"web":revision},"gates":gates,"suites":suites,
            "runner":{"kind":"gha","url":"https://github.com/oyatie/console-next/actions/runs/22/attempts/1"},
            "bake":"normal","approver":null,"issued_at":1797548400}
    });
    fs::write(dir.join("gates.json"), statement.to_string())?;
    assert!(store.get_gates(&digest).is_err());
    for key in ["image", "revision", "artifact", "bake"] {
        let mut invalid = admission.clone();
        invalid[key] = json!("unrelated");
        fs::write(dir.join("admission.json"), invalid.to_string())?;
        assert!(store.get_gates(&digest).is_err());
    }
    fs::write(dir.join("admission.json"), admission.to_string())?;
    let valid = store.get_gates(&digest)?.ok_or("missing gates")?;
    assert_eq!(valid.release_image(&digest), Some(image.clone()));
    assert!(valid.promotion_gates_pass());
    assert_eq!(valid.subject[0].digest["sha256"], artifact);
    use console_ops_adapter_fs::SpoolSet;
    use console_ops_application::promote::{PromoteError, PromoteService};
    use console_ops_application::snapshot::SourceKind;
    use console_ops_application::sources_status::SourceSlot;
    use console_ops_application::victoriametrics::{
        InstantSample, QUERY_PREVIEW_DIGEST_INFO, QUERY_PRODUCTION_HOLD, VictoriaMetricsSnapshot,
    };
    let spools = SpoolSet::open_resilient(&tmp.0);
    let service = PromoteService {
        releases: Some(&store),
        promotions: &*spools.promotions,
        feedback: &*spools.feedback,
        actions: &*spools.actions,
    };
    let now = OffsetDateTime::from_unix_timestamp(1797548410)?;
    let context = Context {
        at: now,
        operator: Operator {
            person: "reviewer".into(),
            method: "access-jwt".into(),
        },
        support_ref: "test".into(),
    };
    let sample = InstantSample {
        metric: [("digest".into(), digest.clone())].into(),
        timestamp_s: 1797548410.0,
        value: 1.0,
    };
    let mut vm = SourceSlot::new(
        "vm",
        SourceKind::VictoriaMetrics,
        "vm".into(),
        std::num::NonZeroU64::MIN,
    );
    vm.begin_read(now);
    vm.finish_ok(VictoriaMetricsSnapshot {
        series: [
            (QUERY_PRODUCTION_HOLD.into(), vec![sample.clone()]),
            (QUERY_PREVIEW_DIGEST_INFO.into(), vec![sample]),
        ]
        .into(),
        targets: vec![],
    });
    let view = service.build_view(&vm, now).map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        view.state.reason(),
        Some("Production OCI channel is on hold")
    );
    assert_eq!(view.release_image, Some(image));
    assert!(matches!(
        service.request_promote(&digest, "normal", &vm, &context),
        Err(PromoteError::EvidenceUnavailable)
    ));

    for path in [
        "/predicate/suites/0/run_attempt",
        "/predicate/gates/2/result",
        "/predicate/inputs/web",
        "/subject/0/digest/sha256",
    ] {
        let mut invalid = statement.clone();
        *invalid.pointer_mut(path).ok_or("bad fixture")? = json!(2);
        fs::write(dir.join("gates.json"), invalid.to_string())?;
        assert!(store.get_gates(&digest).is_err());
    }
    Ok(())
}
