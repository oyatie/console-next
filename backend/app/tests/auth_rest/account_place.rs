// SPDX-License-Identifier: LicenseRef-Proprietary
//! regression: whoever managed logins in one company of a customer issued codes for, and reset, the login of anybody
//! without a role title in any other. A login is managed where its person works.
use super::*;

mod lost_phone;
mod older_roles;

const ROUTES: [(&str, &str); 4] = [
    ("/api/v1/auth/admin/otp/issue", "auth.otp.issue"),
    (
        "/api/v1/auth/admin/credential-reset",
        "auth.credential_reset",
    ),
    ("/api/v1/users/{id}/deactivate", "user.deactivate"),
    ("/api/v1/users/{id}/activate", "user.activate"),
];

struct Place {
    entity: Uuid,
    branch: BranchId,
}

struct Manager {
    id: UserId,
    token: String,
    key: WebauthnAuthenticator<SoftPasskey>,
    credential: String,
}

struct Fixture {
    pool: PgPool,
    service: axum::Router,
    founder: UserId,
}

async fn fixture(pool: PgPool) -> Fixture {
    let key = SigningKey::generate();
    let private = key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string();
    let public = key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let branch = seed_branch(&pool, "Founding region", "Founding branch").await;
    let founder =
        seed_user_with_branch(&pool, "Founder", "010-6140-0000", "SUPER_ADMIN", branch).await;
    let service = build_router(app_state(pool.clone(), private, public).unwrap());
    Fixture {
        pool,
        service,
        founder,
    }
}

impl Fixture {
    async fn run(&self, sql: &'static str, ids: &[Uuid]) {
        let mut tx = self.pool.begin().await.unwrap();
        // The home branch is command-only; the fixture writes past its guard.
        if sql.starts_with("UPDATE employees") {
            sqlx::query("SET LOCAL session_replication_role = replica")
                .execute(tx.as_mut())
                .await
                .unwrap();
        }
        let query = ids.iter().fold(
            sqlx::query(sql).bind(OrgId::one().as_uuid()),
            |query, id| query.bind(id),
        );
        query.execute(tx.as_mut()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// A company of the customer with one workplace.
    async fn company(&self, name: &str) -> Place {
        let branch = seed_branch(&self.pool, name, name).await;
        let entity = Uuid::new_v4();
        let founder = *self.founder.as_uuid();
        self.run("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode,created_by) VALUES ($1,$2,'INDIVIDUAL','SETUP',$3)", &[entity, founder]).await;
        self.run("INSERT INTO workplaces (org_id,legal_entity_id,default_branch_id,created_change_mode,created_by) VALUES ($1,$2,$3,'SETUP',$4)", &[entity, *branch.as_uuid(), founder]).await;
        Place { entity, branch }
    }

    /// Somebody who manages logins in one company, or in all of them.
    async fn manager(&self, entity: Option<Uuid>) -> Manager {
        let id = self.login(None).await;
        self.give(id, "access", &["view", "edit"], entity).await;
        let id = UserId::from_uuid(id);
        let (token, key, credential) =
            passkey_session_with_key(&self.service, &self.pool, id).await;
        Manager {
            id,
            token,
            key,
            credential,
        }
    }

    /// A right over one company, or over all of them.
    async fn give(&self, id: Uuid, domain: &str, levels: &[&str], entity: Option<Uuid>) {
        let role = Uuid::new_v4();
        let founder = *self.founder.as_uuid();
        self.run("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,$2::text,'ACTIVE',1,$3)", &[role, founder]).await;
        self.run("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,$2::text,'ACTIVE','SETUP',$3)", &[role, founder]).await;
        sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,$3,$4)")
            .bind(OrgId::one().as_uuid()).bind(role).bind(domain).bind(levels).execute(&self.pool).await.unwrap();
        sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,legal_entity_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) VALUES ($1,$2,$3,$4,$5,now() - interval '1 hour',true,'SETUP','INITIAL',$6)")
            .bind(OrgId::one().as_uuid()).bind(id).bind(role)
            .bind(if entity.is_some() { "LEGAL_ENTITY" } else { "TENANT" })
            .bind(entity).bind(founder).execute(&self.pool).await.unwrap();
    }

    async fn employee(&self, home: Option<&Place>) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO employees (org_id,id,company,name,position,job,source_filename,source_sheet,source_row,source_key,hire_date) VALUES ($1,$2,'Co','Person','Staff','Work','console','console',1,gen_random_uuid()::text,'2025-01-02')")
            .bind(OrgId::one().as_uuid()).bind(id).execute(&self.pool).await.unwrap();
        if let Some(home) = home {
            self.run(
                "UPDATE employees SET home_branch_id = $3 WHERE org_id = $1 AND id = $2",
                &[id, *home.branch.as_uuid()],
            )
            .await;
        }
        id
    }

    /// A login without a role title, linked to a person's job when one is given.
    async fn login(&self, employee: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO users (org_id,id,display_name,roles,employee_id) VALUES ($1,$2,'Person','{}',$3)")
            .bind(OrgId::one().as_uuid()).bind(id).bind(employee).execute(&self.pool).await.unwrap();
        id
    }

    /// The person of `first` has a second job.
    async fn second_job(&self, first: Uuid, home: &Place) {
        let second = self.employee(Some(home)).await;
        self.run("INSERT INTO employee_person_bindings (org_id,employee_id,person_id,payload_digest,origin) SELECT org_id,$3,person_id,payload_digest,'binding' FROM employee_person_bindings WHERE org_id = $1 AND employee_id = $2", &[first, second]).await;
    }

    async fn call(&self, by: &mut Manager, route: &str, login: Uuid) -> (StatusCode, Value) {
        let step_up = start_step_up_assertion(&self.service, &mut by.key, &by.credential).await;
        let uri = route.replace("{id}", &login.to_string());
        let mut body = json!({ "step_up": step_up });
        if uri == route {
            body["user_id"] = json!(login);
        }
        let response = post_raw(self.service.clone(), &uri, Some(&by.token), body).await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn open(&self, by: &Manager, login: Uuid) -> StatusCode {
        let request = Request::builder()
            .uri(format!("/api/v1/users/{login}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", by.token))
            .body(Body::empty())
            .unwrap();
        self.service
            .clone()
            .oneshot(request)
            .await
            .unwrap()
            .status()
    }

    async fn held(&self, login: Uuid) -> (i64, i64, bool) {
        sqlx::query_as(HELD)
            .bind(login)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

/// What a refusal must leave as it was: codes, passkeys, and whether the login is open.
const HELD: &str = "SELECT (SELECT count(*) FROM auth_bootstrap_credentials WHERE user_id = u.id), \
     (SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = u.id), u.is_active FROM users u WHERE u.id = $1";

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_login_is_managed_only_where_its_person_works(pool: PgPool) {
    let f = fixture(pool).await;
    let (here, there) = (f.company("Here").await, f.company("There").await);
    let mut local = f.manager(Some(here.entity)).await;
    let mut company_wide = f.manager(None).await;

    let of = async |home: Option<&Place>| f.login(Some(f.employee(home).await)).await;
    let (elsewhere, unplaced, nobody) =
        (of(Some(&there)).await, of(None).await, f.login(None).await);
    let first = f.employee(Some(&here)).await;
    let both = f.login(Some(first)).await;
    f.second_job(first, &there).await;
    let own = of(Some(&here)).await;
    // Somebody who signs in already: the passkey must survive a refused reset.
    passkey_session_with_key(&f.service, &f.pool, UserId::from_uuid(both)).await;
    assert_eq!(f.held(both).await.1, 1);
    // Old memberships say the opposite; the place of work decides.
    for (login, place) in [(elsewhere, &here), (own, &there)] {
        f.run(
            "INSERT INTO user_branches (org_id, user_id, branch_id) VALUES ($1, $2, $3)",
            &[login, *place.branch.as_uuid()],
        )
        .await;
    }
    // The login hangs on a job that ended elsewhere; the person works here now.
    let ended = f.employee(Some(&there)).await;
    let moved = f.login(Some(ended)).await;
    f.second_job(ended, &here).await;
    f.run("UPDATE employees SET employment_status = 'EXITED', exit_date = '2026-01-31' WHERE org_id = $1 AND id = $2", &[ended]).await;

    for login in [elsewhere, unplaced, nobody] {
        assert_eq!(f.open(&local, login).await, StatusCode::NOT_FOUND);
        assert_eq!(f.open(&company_wide, login).await, StatusCode::OK);
    }
    for login in [own, moved, both] {
        assert_eq!(f.open(&local, login).await, StatusCode::OK);
    }

    for (route, attempt) in ROUTES {
        let unknown = f.call(&mut local, route, Uuid::new_v4()).await;
        assert!(unknown.0.is_client_error(), "{unknown:?}");
        for login in [elsewhere, unplaced, nobody, both] {
            let before = f.held(login).await;
            let answer = f.call(&mut local, route, login).await;
            if login == both {
                // The manager sees this person, so the answer says why.
                assert_eq!(answer.0, StatusCode::FORBIDDEN, "{route} {answer:?}");
                assert_eq!(answer.1["error"]["code"], "works_elsewhere_too");
            } else {
                assert_eq!(answer.0, unknown.0, "{route} {answer:?}");
                assert_eq!(answer.1["error"]["code"], unknown.1["error"]["code"]);
                assert_eq!(answer.1["error"]["message"], unknown.1["error"]["message"]);
            }
            assert_eq!(f.held(login).await, before, "{route}: untouched");
            let written: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM audit_events WHERE action = 'user.login.refused' AND actor = $1 \
                    AND target_id = $2::text AND after_snap ->> 'attempt' = $3",
            )
            .bind(local.id.as_uuid())
            .bind(login)
            .bind(attempt)
            .fetch_one(&f.pool)
            .await
            .unwrap();
            assert_eq!(written, 1, "{route}: the attempt is written down");
        }
        for login in [own, moved] {
            let (status, body) = f.call(&mut local, route, login).await;
            assert!(status.is_success(), "{route} {status} {body}");
        }
        for login in [elsewhere, nobody] {
            let (status, body) = f.call(&mut company_wide, route, login).await;
            assert!(status.is_success(), "{route} {status} {body}");
            // As before for the next route.
            sqlx::query("DELETE FROM auth_bootstrap_credentials WHERE user_id = $1")
                .bind(login)
                .execute(&f.pool)
                .await
                .unwrap();
        }
    }
}

/// The link moves to somebody elsewhere while the code is on its way: the locked account decides.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_login_that_moves_meanwhile_is_refused(pool: PgPool) {
    let f = fixture(pool).await;
    let (here, there) = (f.company("Here").await, f.company("There").await);
    let mut local = f.manager(Some(here.entity)).await;
    let login = f.login(Some(f.employee(Some(&here)).await)).await;
    let elsewhere = f.employee(Some(&there)).await;

    let mut held = f.pool.begin().await.unwrap();
    sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
        .bind(login)
        .bind(elsewhere)
        .execute(held.as_mut())
        .await
        .unwrap();
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(held.as_mut())
        .await
        .unwrap();
    let waiting = async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() \
                AND wait_event_type = 'Lock' AND $1 = ANY(pg_blocking_pids(pid)))",
        )
        .bind(blocker)
        .fetch_one(&f.pool)
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        held.commit().await.unwrap();
    };
    let route = ROUTES[0].0;
    let ((status, body), ()) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(f.call(&mut local, route, login), waiting)
    })
    .await
    .expect("the code waits for whoever changes the account");
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(f.held(login).await, (0, 0, true));
}
