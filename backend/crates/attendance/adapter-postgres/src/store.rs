// SPDX-License-Identifier: LicenseRef-Proprietary
//! Building the store, with the release toggles its writes follow.

use sqlx::PgPool;

use crate::PgAttendanceStore;

impl PgAttendanceStore {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            declared_hours: false,
        }
    }
    /// Takes hours without clock times (`8h`, `8h+2`) on writes; reads always show them.
    #[must_use]
    pub fn with_declared_hours(mut self, on: bool) -> Self {
        self.declared_hours = on;
        self
    }
}
