// SPDX-License-Identifier: LicenseRef-Proprietary
//! Counts the statements a request sends and the rows that go through their plans, which do not depend on how busy
//! the machine is.

use serde_json::Value;
use std::sync::{Arc, Mutex};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

/// What a step cost: the statements it sent, the rows that went through their plans, the most times one of them went
/// to the month locks or to a pay group's members, and the most passes one of them made over each of [`ONCE`].
#[derive(Clone, Default)]
pub struct Cost(Arc<Mutex<Counted>>);

type Counted = (usize, f64, f64, [f64; 3]);

/// What a statement calls the calculations, lines and closed days it reads for a run and those behind it: read again
/// for each earlier run or month, they are few rows while the statistics are right and whole tables while they are not.
pub const ONCE: [&str; 3] = ["calculated", "listed", "closed"];

impl Cost {
    /// Every request reads something: nothing counted means that the counting is broken.
    pub fn so_far(&self) -> Counted {
        let (statements, rows, again, passes) = *self.0.lock().unwrap();
        assert!(
            statements > 0 && rows > 0.0,
            "{statements} statements, {rows} rows"
        );
        (statements, rows, again, passes)
    }
}

impl Subscriber for Cost {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        match event.metadata().target() {
            "sqlx::query" => self.0.lock().unwrap().0 += 1,
            "sqlx::postgres::notice" => event.record(&mut self.clone()),
            _ => {}
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

impl Visit for Cost {
    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
    fn record_str(&mut self, _: &Field, notice: &str) {
        if let Some((_, plan)) = notice.split_once("plan:") {
            let plan: Value = serde_json::from_str(plan).unwrap();
            let mut cost = self.0.lock().unwrap();
            cost.1 += rows_through(&plan["Plan"]);
            for name in ["period_locks", "members"] {
                cost.2 = cost.2.max(times_to(&plan["Plan"], name));
            }
            for (name, most) in ONCE.iter().zip(&mut cost.3) {
                *most = most.max(passes_over(&plan["Plan"], name));
            }
        }
    }
}

/// How often a plan went to a table or to a named part of its statement.
fn times_to(node: &Value, name: &str) -> f64 {
    let here = node["Relation Name"] == name || node["CTE Name"] == name;
    let below = node["Plans"].as_array().into_iter().flatten();
    f64::from(here) * node["Actual Loops"].as_f64().unwrap_or(0.0)
        + below.map(|node| times_to(node, name)).sum::<f64>()
}

/// The most passes a node made over what the statement calls so; the plan numbers a name it meets again.
fn passes_over(node: &Value, name: &str) -> f64 {
    let alias = node["Alias"].as_str().unwrap_or("");
    let alias = alias.trim_end_matches(|c: char| c == '_' || c.is_ascii_digit());
    let here = f64::from(alias == name) * node["Actual Loops"].as_f64().unwrap_or(0.0);
    let below = node["Plans"].as_array().into_iter().flatten();
    below.fold(here, |most, node| most.max(passes_over(node, name)))
}

/// The rows a plan's node gave or threw away in all its passes, and those of the nodes under it.
fn rows_through(node: &Value) -> f64 {
    let count = |key: &str| node[key].as_f64().unwrap_or(0.0);
    let pass = count("Actual Rows")
        + count("Rows Removed by Filter")
        + count("Rows Removed by Join Filter")
        + count("Rows Removed by Index Recheck");
    let below = node["Plans"].as_array().into_iter().flatten();
    pass * count("Actual Loops") + below.map(rows_through).sum::<f64>()
}

/// Leaves the statistics to the test: the server's own analyze would come within a minute, to some tables before others,
/// and a step would then be planned on another state than the one its test names.
pub const NO_AUTOVACUUM: &str = "DO $$ DECLARE r record; BEGIN FOR r IN SELECT oid::regclass AS name FROM pg_class \
    WHERE relkind = 'r' AND relnamespace = 'public'::regnamespace \
    LOOP EXECUTE format('ALTER TABLE %s SET (autovacuum_enabled = false)', r.name); END LOOP; END $$";

/// Has a connection of the application tell the plan of every statement it ran, for [`Cost`] to count.
// rls-arming: ok the module is loaded as owner; every request runs as console_rt.
pub const EXPLAINED: &str = "RESET ROLE; LOAD 'auto_explain'; SET auto_explain.log_min_duration = 0; \
    SET auto_explain.log_analyze = on; SET auto_explain.log_timing = off; SET auto_explain.log_format = 'json'; \
    SET auto_explain.log_nested_statements = on; SET auto_explain.log_parameter_max_length = 0; \
    SET auto_explain.log_level = 'notice'; SET ROLE console_rt";
