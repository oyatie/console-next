// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Runtime-role RLS proof for `MailReadStore::advance_folder_cursor`.
//!
//! Verifies as `console_rt` (NOBYPASSRLS, FORCE RLS) that advancing a folder
//! cursor for skipped oversized mail is monotonic, strictly gated on the
//! matching `uid_validity`, stamps `last_synced_at`, and cannot touch another
//! tenant's folder.

use console_comms_adapter_postgres::PgMailStore;
use console_comms_application::{
    AccountUpsert, EmailAccountId, ImapFolder, MailReadStore, MailStore, account_config_audit_event,
};
use console_comms_credential_cipher::{
    Aad, CredentialCipher, EnvelopeCredentialCipher, SealedCredential,
};
use console_comms_domain::{FolderRole, MailSecurity};
use console_kernel_core::{OrgId, TraceContext, UserId};
use console_platform_request_context::CURRENT_ORG;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use time::OffsetDateTime;
use uuid::Uuid;

const ORG_B: Uuid = Uuid::from_u128(0x4444_4444_4444_4444_4444_4444_4444_4444);

fn test_cipher() -> EnvelopeCredentialCipher {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode([23u8; 32]);
    EnvelopeCredentialCipher::from_base64_key(&b64).unwrap()
}

async fn runtime_role_pool(owner_pool: &PgPool) -> PgPool {
    let options = owner_pool.connect_options().as_ref().clone();
    PgPoolOptions::new()
        .max_connections(4)
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt").execute(conn).await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .unwrap()
}

async fn seed_org_and_user(owner_pool: &PgPool, org: Uuid, tag: &str) -> UserId {
    let mut tx = owner_pool.begin().await.unwrap();
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name) VALUES ($1, $2, $3) ON CONFLICT (id) DO NOTHING",
    )
    .bind(org)
    .bind(format!("cursor-org-{}", tag.to_lowercase()))
    .bind(format!("Cursor Org {tag}"))
    .execute(&mut *tx)
    .await
    .unwrap();
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id, is_active) \
         VALUES ($1, ARRAY['ADMIN']::text[], $2, true) RETURNING id",
    )
    .bind(format!("Cursor User {tag}"))
    .bind(org)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    UserId::from_uuid(user_id)
}

fn seal(
    cipher: &EnvelopeCredentialCipher,
    org: OrgId,
    account: EmailAccountId,
    field: &str,
) -> SealedCredential {
    let org_s = org.to_string();
    let acc_s = account.to_string();
    cipher
        .encrypt(
            b"secret-pw",
            Aad {
                org_id: &org_s,
                account_id: &acc_s,
                field,
            },
        )
        .unwrap()
}

async fn seed_folder(
    store: &PgMailStore,
    cipher: &EnvelopeCredentialCipher,
    org: OrgId,
    actor: UserId,
) -> Uuid {
    let account = EmailAccountId::new();
    let upsert = AccountUpsert {
        id: account,
        actor,
        display_name: "Mail".to_owned(),
        email_address: format!("cursor-{account}@example.test"),
        from_name: Some("Ops".to_owned()),
        imap_host: "imap.example.test".to_owned(),
        imap_port: 993,
        imap_security: MailSecurity::SslTls,
        imap_username: "ops".to_owned(),
        smtp_host: "smtp.example.test".to_owned(),
        smtp_port: 587,
        smtp_security: MailSecurity::StartTls,
        smtp_username: "ops".to_owned(),
        smtp_password: Some(seal(cipher, org, account, "smtp_password")),
        imap_password: Some(seal(cipher, org, account, "imap_password")),
    };
    let audit = account_config_audit_event(
        actor,
        account,
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .unwrap()
    .with_org(org);
    CURRENT_ORG
        .scope(org, store.upsert_account(upsert, audit))
        .await
        .expect("seed mailbox");
    let folders = [ImapFolder {
        imap_path: "INBOX".to_owned(),
        role: FolderRole::Inbox,
        name: "Inbox".to_owned(),
    }];
    let cursors = CURRENT_ORG
        .scope(org, store.upsert_folders(org, account, &folders))
        .await
        .expect("seed folder");
    cursors[0].folder_id
}

async fn folder_state(owner_pool: &PgPool, folder_id: Uuid) -> (Option<i64>, i64, bool) {
    let mut tx = owner_pool.begin().await.unwrap();
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    let state = sqlx::query_as::<_, (Option<i64>, i64, bool)>(
        "SELECT uid_validity, last_seen_uid, last_synced_at IS NOT NULL \
         FROM email_folders WHERE id = $1",
    )
    .bind(folder_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    state
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn advance_folder_cursor_respects_uid_validity_monotonicity_and_rls(owner_pool: PgPool) {
    let rt_pool = runtime_role_pool(&owner_pool).await;
    let store = PgMailStore::new(rt_pool);
    let cipher = test_cipher();

    let org_a = OrgId::one();
    let org_b = OrgId::from_uuid(ORG_B);
    let actor_a = seed_org_and_user(&owner_pool, *org_a.as_uuid(), "A").await;
    let _actor_b = seed_org_and_user(&owner_pool, *org_b.as_uuid(), "B").await;
    let folder_id = seed_folder(&store, &cipher, org_a, actor_a).await;

    // Before UIDVALIDITY is stamped, advance_folder_cursor must not advance.
    store
        .advance_folder_cursor(org_a, folder_id, 42, 10)
        .await
        .unwrap();
    assert_eq!(folder_state(&owner_pool, folder_id).await, (None, 0, false));

    // Stamp UIDVALIDITY = 42, then advance monotonically.
    store
        .reset_folder_cursor(org_a, folder_id, 42)
        .await
        .unwrap();
    store
        .advance_folder_cursor(org_a, folder_id, 42, 25)
        .await
        .unwrap();
    assert_eq!(
        folder_state(&owner_pool, folder_id).await,
        (Some(42), 25, true)
    );

    // Lower UID must not regress last_seen_uid.
    store
        .advance_folder_cursor(org_a, folder_id, 42, 12)
        .await
        .unwrap();
    assert_eq!(
        folder_state(&owner_pool, folder_id).await,
        (Some(42), 25, true)
    );

    // Stale UIDVALIDITY must never advance last_seen_uid.
    store
        .advance_folder_cursor(org_a, folder_id, 99, 500)
        .await
        .unwrap();
    assert_eq!(
        folder_state(&owner_pool, folder_id).await,
        (Some(42), 25, true)
    );

    // Another tenant cannot advance org A's folder cursor under RLS.
    store
        .advance_folder_cursor(org_b, folder_id, 42, 999)
        .await
        .unwrap();
    assert_eq!(
        folder_state(&owner_pool, folder_id).await,
        (Some(42), 25, true)
    );
}
