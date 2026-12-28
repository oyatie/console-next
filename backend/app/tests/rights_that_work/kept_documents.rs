// SPDX-License-Identifier: LicenseRef-Proprietary
//! A kept original is read where its legal entity is read, also by somebody who knows its id.
use super::where_a_unit_lies::{code_of, places};
use super::*;

async fn upload(who: &Ctx, tag: &str) -> String {
    let b = "documentboundary";
    let body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"kind\"\r\n\r\nOTHER\r\n\
         --{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{tag}.pdf\"\r\n\
         Content-Type: application/pdf\r\n\r\n%PDF-1.7 {tag}\r\n--{b}--\r\n"
    );
    let form = format!("multipart/form-data; boundary={b}");
    let key = Some(Uuid::new_v4());
    let (status, doc) = who
        .raw(
            "POST",
            "/api/v1/entity-documents",
            &form,
            Some(body.into_bytes()),
            key,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{doc}");
    doc["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_document_is_read_where_its_company_is_read(pool: PgPool) {
    let p = places(pool).await;
    let w = &p.w;
    let mut kept = Vec::new();
    for (tag, entity) in [("company-a", &w.le_a), ("company-b", &w.le_b)] {
        let doc = upload(&p.ops, tag).await;
        sqlx::query("UPDATE entity_documents SET legal_entity_id = $2::uuid WHERE id = $1::uuid")
            .bind(&doc)
            .bind(entity)
            .execute(&w.pool)
            .await
            .unwrap();
        kept.push(doc);
    }
    let loose = upload(&p.ops, "not-yet-attached").await;
    let missing = (StatusCode::NOT_FOUND, "document_not_found");
    let record = |doc: &str| format!("/api/v1/entity-documents/{doc}");
    for (kind, node) in [("LEGAL_ENTITY", &w.le_a), ("WORKPLACE", &w.wp_a)] {
        let who = p.holder(kind, node, None).await;
        let own = who.call("GET", &record(&kept[0]), None).await;
        assert_eq!(own.0, StatusCode::OK, "{kind}: {own:?}");
        for doc in [&kept[1], &loose] {
            let answer = who.call("GET", &record(doc), None).await;
            assert_eq!(code_of(&answer), missing, "{kind}: {answer:?}");
            let bytes = format!("{}/content", record(doc));
            let answer = who.call("GET", &bytes, None).await;
            assert_eq!(answer.0, StatusCode::FORBIDDEN, "{kind}: {answer:?}");
        }
        let mine = upload(&who, kind).await;
        let answer = who.call("GET", &record(&mine), None).await;
        assert_eq!(answer.0, StatusCode::OK, "{kind}: {answer:?}");
    }
    let company = p.holder("TENANT", &w.org.to_string(), None).await;
    for doc in kept.iter().chain([&loose]) {
        let answer = company.call("GET", &record(doc), None).await;
        assert_eq!(answer.0, StatusCode::OK, "{answer:?}");
    }
}
