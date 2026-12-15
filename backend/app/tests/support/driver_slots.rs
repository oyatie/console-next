// SPDX-License-Identifier: LicenseRef-Proprietary
//! The import's driver slots, shared by apply and rollback drives, are counted per process
//! ([`MAX_DRIVERS`]), so tests in one process shed each other's drives (503
//! `import_apply_busy`). A test that drives an import takes every slot for its whole run:
//! a detached driver can outlive the request that started it, and a test may hold the real
//! slots on purpose.

use console_hr_adapter_postgres::import::apply_job::MAX_DRIVERS;
use tokio::sync::{Semaphore, SemaphorePermit};

static DRIVER_SLOTS: Semaphore = Semaphore::const_new(MAX_DRIVERS);

/// Every driver slot, until the permit is dropped.
pub async fn every_driver_slot() -> SemaphorePermit<'static> {
    let all = u32::try_from(MAX_DRIVERS).unwrap();
    DRIVER_SLOTS.acquire_many(all).await.unwrap()
}
