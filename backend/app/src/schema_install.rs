//! Fresh schema installation and checksum-preserving historical upgrades.
//! The caller holds SQLx's database lock on a dedicated owner connection.

use std::borrow::Cow;
use std::time::Duration;

use sqlx::PgConnection;
use sqlx::migrate::{Migrate, MigrateError, Migration, Migrator};

#[path = "schema_install_lineage.rs"]
mod lineage;
use lineage::one_lineage;

use crate::{AppError, MIGRATOR};

static BASELINE: Migrator = sqlx::migrate!("../crates/platform/db/baseline");
const BASELINE_THROUGH: i64 = 225;

/// How often one install waits for tables in use, over all of its migrations. Each try may hold up
/// other requests on those tables for as long as it asks for the lock.
const LOCK_WAITS: u32 = 10;
const LOCK_WAIT: Duration = Duration::from_secs(5);

pub(super) async fn run(connection: &mut PgConnection) -> Result<(), AppError> {
    let exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(&mut *connection)
            .await?;
    if !exists {
        require_empty_schema(connection).await?;
    }
    connection
        .ensure_migrations_table(&MIGRATOR.table_name)
        .await
        .map_err(migration_error)?;
    protect_ledger(connection).await?;

    let applied = connection
        .list_applied_migrations(&MIGRATOR.table_name)
        .await
        .map_err(migration_error)?;
    if applied.is_empty() {
        require_empty_schema(connection).await?;
    }
    let fresh = applied.first().is_none_or(|entry| entry.version == 0);
    let migrations = if fresh {
        BASELINE
            .iter()
            .chain(
                MIGRATOR
                    .iter()
                    .filter(|migration| migration.version > BASELINE_THROUGH),
            )
            .cloned()
            .collect()
    } else {
        MIGRATOR.iter().cloned().collect()
    };
    let migrator = install_migrator(migrations);

    // Validate every known checksum before SQLx applies a late timestamp migration.
    if !one_lineage(&applied, &migrator) {
        return Err(AppError::Config(
            "migration ledger differs from its immutable install lineage".into(),
        ));
    }
    tracing::info!(fresh_baseline = fresh, "validated schema install lineage");
    apply(&migrator, connection, async || {
        tokio::time::sleep(LOCK_WAIT).await
    })
    .await
}

/// The release in use keeps serving during an upgrade, so a migration asks for each table's lock for
/// a few seconds only. A longer request may refuse it, and so may one that takes the same tables in
/// another order. A caller takes a failed install as final. So after a refused lock it waits and
/// goes on from the first missing migration.
async fn apply(
    migrator: &Migrator,
    connection: &mut PgConnection,
    mut wait: impl AsyncFnMut(),
) -> Result<(), AppError> {
    let mut waits = 0;
    loop {
        let Err(error) = migrator.run(&mut *connection).await else {
            return Ok(());
        };
        let Some(version) = refused_a_lock(migrator, &error) else {
            return Err(migration_error(error));
        };
        if waits == LOCK_WAITS {
            return Err(AppError::Internal(format!(
                "migration run failed: {error}; a table was still in use after {waits} waits, and nothing of migration {version} was applied"
            )));
        }
        waits += 1;
        tracing::warn!(
            version,
            waits,
            most = LOCK_WAITS,
            "a table is in use; the migration was rolled back and is tried again"
        );
        wait().await;
    }
}

/// The migration that was refused a lock, by its time limit (55P03) or to end a deadlock (40P01), if
/// its transaction took back all it had done. One without a transaction may leave something behind,
/// such as an INVALID index.
fn refused_a_lock(migrator: &Migrator, error: &MigrateError) -> Option<i64> {
    let MigrateError::ExecuteMigration(sqlx::Error::Database(refusal), version) = error else {
        return None;
    };
    let is_whole = |migration: &Migration| migration.version == *version && !migration.no_tx;
    (matches!(refusal.code().as_deref(), Some("55P03" | "40P01")) && migrator.iter().any(is_whole))
        .then_some(*version)
}

/// `locking: false`: the caller retains the same SQLx lock through Apalis
/// reconciliation. `ignore_missing` (BG-4): a rollback runs the previous
/// release's migrate on a schema one or more releases ahead (expand/contract
/// keeps it compatible); the versions it does not embed are not an error.
fn install_migrator(migrations: Vec<Migration>) -> Migrator {
    Migrator {
        migrations: Cow::Owned(migrations),
        locking: false,
        ignore_missing: true,
        ..Migrator::DEFAULT
    }
}

fn migration_error(error: MigrateError) -> AppError {
    AppError::Internal(format!("migration run failed: {error}"))
}

async fn protect_ledger(connection: &mut PgConnection) -> Result<(), AppError> {
    let owned: bool = sqlx::query_scalar(
        "SELECT relkind = 'r' AND relowner = current_user::regrole
         FROM pg_class WHERE oid = 'public._sqlx_migrations'::regclass",
    )
    .fetch_one(&mut *connection)
    .await?;
    if !owned {
        return Err(AppError::Config(
            "migration ledger must be owned by the migration role".into(),
        ));
    }
    // Creation can inherit table defaults. Runtime credentials must never be
    // able to erase the baseline entry and make an old binary replay seeds.
    sqlx::raw_sql(
        "REVOKE ALL ON public._sqlx_migrations FROM PUBLIC, console_rt,
         console_leave_cmd, console_ontology_cmd, console_platform_force_cmd,
         console_leave_definer, console_ontology_writer;
         REVOKE ALL (version, description, installed_on, success, checksum, execution_time)
         ON public._sqlx_migrations FROM PUBLIC, console_rt,
         console_leave_cmd, console_ontology_cmd, console_platform_force_cmd,
         console_leave_definer, console_ontology_writer",
    )
    .execute(&mut *connection)
    .await?;
    let private: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (
            SELECT 1 FROM pg_class c,
            LATERAL aclexplode(coalesce(c.relacl, acldefault('r', c.relowner))) a
            WHERE c.oid = 'public._sqlx_migrations'::regclass AND a.grantee <> c.relowner
            UNION ALL
            SELECT 1 FROM pg_attribute column_acl
            JOIN pg_class c ON c.oid = column_acl.attrelid,
            LATERAL aclexplode(column_acl.attacl) a
            WHERE c.oid = 'public._sqlx_migrations'::regclass AND a.grantee <> c.relowner
        )",
    )
    .fetch_one(&mut *connection)
    .await?;
    if !private {
        return Err(AppError::Config(
            "unexpected non-owner migration-ledger grant".into(),
        ));
    }
    Ok(())
}

async fn require_empty_schema(connection: &mut PgConnection) -> Result<(), AppError> {
    // SQLx can leave an empty ledger after an interrupted transactional apply.
    // Only that table, its index and its row/array types are safe retry artifacts.
    let empty: bool = sqlx::query_scalar(
        "WITH ledger AS (SELECT to_regclass('public._sqlx_migrations') AS id),
         user_schemas AS (
             SELECT oid FROM pg_namespace
             WHERE NOT starts_with(nspname, 'pg_') AND nspname <> 'information_schema'
         )
         SELECT NOT (
             EXISTS (SELECT 1 FROM pg_namespace WHERE NOT starts_with(nspname, 'pg_')
                     AND nspname NOT IN ('public', 'information_schema'))
             OR EXISTS (SELECT 1 FROM pg_class c WHERE c.relnamespace IN (SELECT oid FROM user_schemas)
                        AND c.oid IS DISTINCT FROM (SELECT id FROM ledger)
                        AND NOT EXISTS (SELECT 1 FROM pg_index i
                                        WHERE i.indexrelid = c.oid AND i.indrelid = (SELECT id FROM ledger)))
             OR EXISTS (SELECT 1 FROM pg_proc WHERE pronamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_type t WHERE t.typnamespace IN (SELECT oid FROM user_schemas)
                        AND t.typrelid IS DISTINCT FROM (SELECT id FROM ledger)
                        AND NOT EXISTS (SELECT 1 FROM pg_type row_type WHERE row_type.oid = t.typelem
                                        AND row_type.typrelid = (SELECT id FROM ledger)))
             OR EXISTS (SELECT 1 FROM pg_extension WHERE extname <> 'plpgsql')
             OR EXISTS (SELECT 1 FROM pg_collation WHERE collnamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_operator WHERE oprnamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_conversion WHERE connamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_ts_config WHERE cfgnamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_ts_dict WHERE dictnamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_ts_parser WHERE prsnamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_ts_template WHERE tmplnamespace IN (SELECT oid FROM user_schemas))
             OR EXISTS (SELECT 1 FROM pg_largeobject_metadata)
             OR EXISTS (SELECT 1 FROM pg_event_trigger)
             OR EXISTS (SELECT 1 FROM pg_foreign_server)
             OR EXISTS (SELECT 1 FROM pg_foreign_data_wrapper)
             OR EXISTS (SELECT 1 FROM pg_publication)
             OR EXISTS (
                 SELECT 1 FROM pg_default_acl d
                 WHERE NOT (
                     d.defaclrole = 'console_app'::regrole
                     AND d.defaclnamespace = 'public'::regnamespace
                     AND d.defaclobjtype = 'r'
                     AND (SELECT count(*) FROM aclexplode(d.defaclacl)) = 4
                     AND NOT EXISTS (
                         SELECT 1 FROM aclexplode(d.defaclacl) a
                         WHERE a.grantee <> 'console_rt'::regrole OR a.is_grantable
                            OR a.privilege_type NOT IN ('SELECT', 'INSERT', 'UPDATE', 'DELETE')
                     )
                 )
             )
         )",
    )
    .fetch_one(&mut *connection)
    .await?;
    if !empty {
        return Err(AppError::Config(
            "refusing fresh installation into an occupied database without a proven migration lineage".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "schema_install_tests.rs"]
mod tests;

#[cfg(all(test, feature = "test-postgres"))]
#[path = "schema_install_lock_tests.rs"]
mod lock_tests;
