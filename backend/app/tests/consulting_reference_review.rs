// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "consulting")]
#![allow(clippy::unwrap_used)]
#[path = "support/http.rs"]
mod http;

use ::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const BIND: &str = "/api/v1/consulting/reference-bindings";
async fn enroll(pool: &PgPool, org: Uuid) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'consulting',true,'consulting qualification')").bind(org).execute(pool).await.unwrap();
}

async fn sources(ctx: &http::Ctx, kind: &str) -> Vec<Value> {
    let (status, body) = ctx
        .call(
            "GET",
            &format!("/api/v1/consulting/reference-sources?kind={kind}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{kind}: {body}");
    body["items"].as_array().unwrap().clone()
}

async fn bind(ctx: &http::Ctx, kind: &str, source: &Value) -> Value {
    let input = json!({"kind":kind,"sourceId":source["id"],"sourceVersion":source["version"]});
    let lookup = format!(
        "{}?kind={}&sourceId={}&sourceVersion={}",
        BIND,
        kind,
        source["id"].as_str().unwrap(),
        source["version"].as_str().unwrap()
    );
    let (status, missing) = ctx.call("GET", &lookup, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    let (status, first) = ctx.call("POST", BIND, Some(input.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{kind}: {first}");
    let (status, second) = ctx.call("POST", BIND, Some(input)).await;
    assert_eq!(status, StatusCode::OK, "{kind}: {second}");
    assert_eq!(first, second);
    let (status, recovered) = ctx.call("GET", &lookup, None).await;
    assert_eq!(status, StatusCode::OK, "{recovered}");
    assert_eq!(recovered, first);
    first["id"].clone()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn reviewed_sources_use_their_owners_and_bind_only_the_exact_tenant_revision(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["EXECUTIVE"]).await;
    let (other, ..) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enroll(&pool, org).await;
    let role: Uuid = sqlx::query_scalar("INSERT INTO policy_roles(org_id,role_key,display_name,status,is_system) VALUES($1,'reference_reviewer','Reference reviewer','ACTIVE',false) RETURNING id").bind(org).fetch_one(&pool).await.unwrap();
    for (feature, level) in [
        ("consulting_manage", "allow"),
        ("lifecycle_manage", "deny"),
        ("role_manage", "allow"),
        ("evidence_attach", "allow"),
        ("kpi_read", "allow"),
    ] {
        sqlx::query("INSERT INTO policy_role_permissions(org_id,role_id,feature_key,permission_level) VALUES($1,$2,$3,$4)").bind(org).bind(role).bind(feature).bind(level).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO user_role_assignments(org_id,user_id,role_id) VALUES($1,$2,$3)")
        .bind(org)
        .bind(user.as_uuid())
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let ctx = http::ctx(&pool, org, user, &["EXECUTIVE"], None).await;
    let document = |owner: Uuid| {
        sqlx::query_scalar::<_, Uuid>("INSERT INTO document_versions(org_id,document_ref,version_no,content_hash,storage_key,file_type,byte_size) VALUES($1,'Report',1,repeat('a',64),'report.docx','docx',52) RETURNING id").bind(owner)
    };
    let own = document(org).fetch_one(&pool).await.unwrap();
    let foreign = document(other).fetch_one(&pool).await.unwrap();
    let (status, _) = ctx
        .call(
            "GET",
            "/api/v1/consulting/reference-sources?kind=DOCUMENT",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = ctx
        .call(
            "POST",
            BIND,
            Some(json!({"kind":"DOCUMENT","sourceId":own,"sourceVersion":"1"})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    sqlx::query("UPDATE policy_role_permissions SET permission_level='allow' WHERE org_id=$1 AND role_id=$2 AND feature_key='lifecycle_manage'").bind(org).bind(role).execute(&pool).await.unwrap();
    let documents = sources(&ctx, "DOCUMENT").await;
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0]["id"], own.to_string());
    for (id, revision) in [
        (foreign, documents[0]["version"].clone()),
        (own, json!("stale")),
    ] {
        let (status, body) = ctx
            .call(
                "POST",
                BIND,
                Some(json!({"kind":"DOCUMENT","sourceId":id,"sourceVersion":revision})),
            )
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }
    let bound = bind(&ctx, "DOCUMENT", &documents[0]).await;
    let (status, choices) = ctx
        .call("GET", "/api/v1/consulting/options?kind=DOCUMENT", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(choices["items"][0]["id"], bound);
    let metrics = sources(&ctx, "KPI_DEFINITION").await;
    assert_eq!(metrics.len(), 7);
    bind(&ctx, "KPI_DEFINITION", &metrics[0]).await;

    // Only an admissible original is eligible. Review status without original custody is insufficient.
    let evidence:Uuid=sqlx::query_scalar("INSERT INTO docs_evidence_objects(org_id,code,title,source_type,source_id,classification,admissibility_status,created_by,updated_by) VALUES($1,'EV-TEST','Report','external_document','report','INTERNAL','REVIEW_NEEDED',$2,$2) RETURNING id").bind(org).bind(user.as_uuid()).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO docs_evidence_copies(org_id,evidence_object_id,copy_kind,storage_provider,storage_object_id,digest_sha256,content_type,size_bytes,created_by) VALUES($1,$2,'ORIGINAL','local','report',repeat('a',64),'application/pdf',52,$3)").bind(org).bind(evidence).bind(user.as_uuid()).execute(&pool).await.unwrap();
    assert!(sources(&ctx, "EVIDENCE").await.is_empty());
    sqlx::query("UPDATE docs_evidence_objects SET admissibility_status='ADMISSIBLE' WHERE id=$1")
        .bind(evidence)
        .execute(&pool)
        .await
        .unwrap();
    let originals = sources(&ctx, "EVIDENCE").await;
    assert_eq!(originals[0]["id"], evidence.to_string());
    bind(&ctx, "EVIDENCE", &originals[0]).await;

    let command_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_ontology_cmd")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    let registry = console_ontology_adapter_postgres::PgOntologyStore::new_with_command_pool(
        runtime,
        command_pool,
    );
    let types = console_platform_request_context::scope_org(
        console_kernel_core::OrgId::from_uuid(org),
        console_ontology_adapter_postgres::seed::seed_c_chain_object_types(
            &registry,
            user,
            time::OffsetDateTime::now_utc(),
        ),
    )
    .await
    .unwrap();
    let object_type = types.first().unwrap().id;
    let instance:Uuid=sqlx::query_scalar("INSERT INTO ont_instances(org_id,object_type_id,title,lifecycle_state) VALUES($1,$2,'Handover','active') RETURNING id").bind(org).bind(object_type.as_uuid()).fetch_one(&pool).await.unwrap();
    sqlx::query("WITH rev AS (INSERT INTO ont_instance_revisions(org_id,instance_id,version,valid_from,prev_hash,row_hash) VALUES($1,$2,1,now(),repeat('0',64),repeat('a',64)) RETURNING id) UPDATE ont_instances SET current_revision_id=rev.id FROM rev WHERE ont_instances.id=$2").bind(org).bind(instance).execute(&pool).await.unwrap();
    let (status, _) = ctx
        .call(
            "GET",
            "/api/v1/consulting/reference-sources?kind=ONTOLOGY_INSTANCE",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let registry_admin = http::add_user(&pool, org, &["SUPER_ADMIN"]).await;
    sqlx::query("INSERT INTO user_role_assignments(org_id,user_id,role_id) VALUES($1,$2,$3)")
        .bind(org)
        .bind(registry_admin.as_uuid())
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let registry_ctx = http::ctx(&pool, org, registry_admin, &["SUPER_ADMIN"], None).await;
    let instances = sources(&registry_ctx, "ONTOLOGY_INSTANCE").await;
    assert_eq!(instances[0]["id"], instance.to_string());
    bind(&registry_ctx, "ONTOLOGY_INSTANCE", &instances[0]).await;
    let (bindings, audits):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM consulting_reference_bindings WHERE org_id=$1 AND evaluated_by IN ($2,$3)),(SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='consulting.reference.bind')").bind(org).bind(user.as_uuid()).bind(registry_admin.as_uuid()).fetch_one(&pool).await.unwrap();
    assert_eq!((bindings, audits), (4, 4));
    sqlx::query("UPDATE tenant_module_enrollments SET enabled=false WHERE org_id=$1 AND module_key='consulting'").bind(org).execute(&pool).await.unwrap();
    let (status, body) = ctx
        .call(
            "POST",
            BIND,
            Some(json!({"kind":"DOCUMENT","sourceId":own,"sourceVersion":documents[0]["version"]})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}
