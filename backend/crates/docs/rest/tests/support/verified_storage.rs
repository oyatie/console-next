// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{EvidenceId, UserId};
use sqlx::PgPool;
use uuid::Uuid;

/// Seed the storage service's persisted WORM-replica result.  This fixture
/// models the output of `EvidenceStorageService::replicate_once`, rather than
/// an EV-command claim: the only fields the EV trigger trusts are the row's
/// tenant, verified replica state/time, immutable object key, and checksum.
pub(crate) fn verification_time() -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(1_760_000_000).unwrap()
}

pub(crate) async fn seed_verified_storage_attestation(
    owner_pool: &PgPool,
    org: Uuid,
    actor: UserId,
    storage_key: &str,
    digest_hex: &str,
) -> EvidenceId {
    let mut tx = owner_pool
        .begin()
        .await
        .expect("begin owner seed transaction");
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .expect("disable RLS for owner fixture");

    let region_id: Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind(format!("Evidence region {}", Uuid::new_v4()))
            .bind(org)
            .fetch_one(&mut *tx)
            .await
            .expect("seed region");
    let branch_id: Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(region_id)
    .bind(format!("Evidence branch {}", Uuid::new_v4()))
    .bind(org)
    .fetch_one(&mut *tx)
    .await
    .expect("seed branch");
    let customer_id: Uuid = sqlx::query_scalar(
        "INSERT INTO registry_customers (branch_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(branch_id)
    .bind("Evidence customer")
    .bind(org)
    .fetch_one(&mut *tx)
    .await
    .expect("seed customer");
    let site_id: Uuid = sqlx::query_scalar(
        "INSERT INTO registry_sites (customer_id, branch_id, name, org_id) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(customer_id)
    .bind(branch_id)
    .bind("Evidence site")
    .bind(org)
    .fetch_one(&mut *tx)
    .await
    .expect("seed site");
    let suffix = (Uuid::new_v4().as_u128() % 10_000) as u16;
    let equipment_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO registry_equipment (
            branch_id, customer_id, site_id, equipment_no, management_no,
            manufacturer_code, kind_code, power_code, status,
            specification, ton_text, model, source_sheet, source_row, org_id
        ) VALUES ($1, $2, $3, $4, $5, 'S', 'T', 'R', '임대', '좌식', '2.5', 'Model', 'test', 1, $6)
        RETURNING id
        "#,
    )
    .bind(branch_id)
    .bind(customer_id)
    .bind(site_id)
    .bind(format!("EVD01-{suffix:04}"))
    .bind(format!("M{suffix:04}"))
    .bind(org)
    .fetch_one(&mut *tx)
    .await
    .expect("seed equipment");
    let work_order_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO work_orders (
            id, request_no, branch_id, equipment_id, customer_id, site_id,
            requested_by, status, priority, symptom, result_type, org_id
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, 'REPORT_SUBMITTED', 'P3', 'Evidence fixture', 'COMPLETED', $8)
        "#,
    )
    .bind(work_order_id)
    // request_no CHECK: ^[0-9]{8}-[0-9]{3}$ (0008_create_work_orders).
    // Using uuid%1000 for the suffix collides across tests on one disposable DB
    // (unique on (org_id, request_no); main CI 31015221797). Derive both halves
    // from the work_order UUID so format + uniqueness hold together.
    .bind({
        let n = work_order_id.as_u128();
        format!("{:08}-{:03}", (n % 100_000_000) as u32, ((n / 100_000_000) % 1000) as u32)
    })
    .bind(branch_id)
    .bind(equipment_id)
    .bind(customer_id)
    .bind(site_id)
    .bind(*actor.as_uuid())
    .bind(org)
    .execute(&mut *tx)
    .await
    .expect("seed work order");

    let media_id = EvidenceId::new();
    sqlx::query(
        r#"
        INSERT INTO evidence_media (
            id, work_order_id, stage, s3_key, content_type, size_bytes,
            checksum_sha256, uploaded_by, worm_replica_status, verified_at,
            retry_count, next_retry_at, org_id
        ) VALUES ($1, $2, 'REPORT', $3, 'application/pdf', 42,
                  encode(decode($4,'hex'),'base64'), $5, 'VERIFIED', $6, 0, $6, $7)
        "#,
    )
    .bind(*media_id.as_uuid())
    .bind(work_order_id)
    .bind(storage_key)
    .bind(digest_hex)
    .bind(*actor.as_uuid())
    .bind(verification_time())
    .bind(org)
    .execute(&mut *tx)
    .await
    .expect("seed verified storage attestation");
    tx.commit()
        .await
        .expect("commit storage attestation fixture");
    media_id
}
