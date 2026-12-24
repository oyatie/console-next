//! Composition seams: adapters the app hands to domain routers.

pub(crate) mod bank_sole_holder;
#[cfg(feature = "ontology")]
pub(crate) mod dispatch;
#[cfg(feature = "attendance")]
pub(crate) mod leave_calendar;
#[cfg(feature = "mail")]
pub(crate) mod mail;
#[cfg(feature = "payroll")]
pub(crate) mod next_payday;
pub(crate) mod orgchange_effects;
pub(crate) mod orgchange_people;
pub(crate) mod orgchange_ports;
pub(crate) mod orgchange_sole_holder;
pub(crate) mod realtime;
pub(crate) mod tenant_config;
