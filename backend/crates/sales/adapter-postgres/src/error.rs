// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::KernelError;
use console_platform_db::DbError;

#[derive(Debug, thiserror::Error)]
pub enum PgSalesError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error(transparent)]
    Domain(#[from] KernelError),
}

impl From<sqlx::Error> for PgSalesError {
    fn from(value: sqlx::Error) -> Self {
        if let Some(error) = value.as_database_error()
            && error.constraint() == Some("sales_listings_equipment_id_org_id_fkey")
            && error.is_foreign_key_violation()
        {
            return KernelError::validation("the linked equipment is unavailable").into();
        }
        Self::Db(DbError::from(value))
    }
}
