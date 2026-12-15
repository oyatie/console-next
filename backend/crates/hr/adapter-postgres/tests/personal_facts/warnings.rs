// SPDX-License-Identifier: LicenseRef-Proprietary
use std::sync::{Arc, Mutex, OnceLock};
use tracing::{
    Event, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
};

#[derive(Clone)]
pub struct Warnings(Arc<Mutex<Vec<String>>>);
impl Default for Warnings {
    fn default() -> Self {
        // Kept registered for the process: while a scoped collector is the only registered
        // dispatcher, another test thread that first reaches a callsite caches it as off for
        // every thread, and this future's warnings go unseen.
        static DISPATCH: OnceLock<tracing::Dispatch> = OnceLock::new();
        DISPATCH.get_or_init(|| tracing::Dispatch::new(Self(Arc::default())));
        Self(Arc::default())
    }
}
impl Warnings {
    pub fn messages(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}
struct Fields(String);
impl Visit for Fields {
    fn record_debug(&mut self, _: &Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{value:?}"));
    }
}
impl Subscriber for Warnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::WARN
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        self.0.lock().unwrap().push(fields.0);
    }
    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::WARN)
    }
}

#[test]
fn a_warning_is_kept_when_another_thread_reached_its_callsite_first() {
    use tracing::instrument::WithSubscriber;
    let warnings = Warnings::default();
    let migration = async {
        std::thread::spawn(report).join().unwrap();
        report();
    };
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(migration.with_subscriber(warnings.clone()));
    assert_eq!(warnings.messages(), ["nationality_unknown"]);
}

fn report() {
    tracing::warn!("nationality_unknown");
}
