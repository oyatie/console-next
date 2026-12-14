//! Only a file that names a crew asks for the crew grant: an importer
//! without it reads an empty answer for a file with no crew, and is refused,
//! with nothing written, for one that names a crew.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use console_kernel_core::BranchScope;
use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Principal, Role};
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::set_up;
use crate::harness::{Importer, importer, table};

const SITE: &str = "Synthetic Site";

pub(crate) async fn applied(i: &Importer, file: &str, rows: &[&[&str]]) -> Uuid {
    let run = i
        .preview(
            file,
            &[table("Roster", 0, rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_importer_without_the_crew_grant_is_asked_for_it_only_when_the_file_names_a_crew(
    pool: PgPool,
) {
    let i = importer(pool).await;
    set_up(&i, SITE).await;
    let plain = applied(
        &i,
        "plain.xlsx",
        &[
            &["Employee Name", "Hire Date", "Workplace"],
            &["Avery Stone", "2024-03-04", SITE],
        ],
    )
    .await;
    let named = applied(
        &i,
        "named.xlsx",
        &[
            &["Employee Name", "Hire Date", "Workplace", "Crew"],
            &["Blair Hart", "2023-01-02", SITE, "Day Crew"],
        ],
    )
    .await;
    // The people directory, and no attendance grant.
    let directory = Principal::new(
        i.f.principal.user_id,
        i.f.principal.org_id,
        [Role::Member].into(),
        BranchScope::All,
    )
    .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
        Feature::EmployeeDirectoryManage,
        PermissionLevel::Allow,
        BranchScope::All,
    )]);

    let none =
        i.f.hr
            .import_crews(directory.clone(), plain, None)
            .await
            .unwrap();
    assert!(none.crews.is_empty() && none.held.is_empty(), "{none:?}");
    let refused =
        i.f.hr
            .import_crews(directory.clone(), named, None)
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    let refused =
        i.f.hr
            .import_crews(
                i.f.principal.clone(),
                named,
                Some("import-crews-key-0003".into()),
            )
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    assert_eq!(
        i.count("SELECT count(*) FROM attendance_crews WHERE org_id = $1")
            .await,
        0,
        "a refusal writes nothing"
    );
}
