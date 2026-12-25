// SPDX-License-Identifier: LicenseRef-Proprietary
//! One employee's placements with the names of their places.

use console_entity_application::{Actor, AssignmentView, EntityNames};
use console_platform_db::with_org_conn;
use sqlx::Row;
use uuid::Uuid;

use crate::assignment::view;
use crate::{PgEntityError, PgEntityStore};

impl PgEntityStore {
    /// One employee's placements, newest first (superseded corrections left out).
    ///
    /// # Errors
    /// Database faults.
    pub async fn list_assignments(
        &self,
        actor: &Actor,
        employee_id: Uuid,
    ) -> Result<Vec<AssignmentView>, PgEntityError> {
        let granted = actor.scope.granted().map(<[Uuid]>::to_vec);
        with_org_conn(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                // A row the grants reach carries today's names, as the list of legal entities shows them: the
                // same grants put its entity and its workplace on that list.
                let rows = sqlx::query(
                    "SELECT a.id, a.employee_id, a.legal_entity_id, a.workplace_id, a.valid_from, a.valid_to, a.cause, \
                            company.name, company.display_name, company.english_name, place.name AS workplace_name FROM employment_assignments a \
                     LEFT JOIN LATERAL (SELECT r.name, r.display_name, r.english_name FROM legal_entity_revisions r \
                                        WHERE r.org_id = a.org_id AND r.legal_entity_id = a.legal_entity_id \
                                        ORDER BY r.effective_from > entity_today(), abs(r.effective_from - entity_today()), r.version DESC LIMIT 1) company ON true \
                     LEFT JOIN LATERAL (SELECT r.name FROM workplace_revisions r WHERE r.org_id = a.org_id AND r.workplace_id = a.workplace_id \
                                        ORDER BY r.effective_from > entity_today(), abs(r.effective_from - entity_today()), r.version DESC LIMIT 1) place ON true \
                     WHERE a.employee_id = $1 AND a.superseded_at IS NULL \
                       AND ($2::uuid[] IS NULL OR a.legal_entity_id = ANY($2) OR a.workplace_id = ANY($2)) ORDER BY a.valid_from DESC",
                )
                .bind(employee_id)
                .bind(granted)
                .fetch_all(tx.as_mut())
                .await?;
                Ok(rows
                    .iter()
                    .map(|r| {
                        let name: Option<String> = r.try_get("name")?;
                        Ok(AssignmentView {
                            legal_entity_names: match name {
                                Some(name) => Some(EntityNames {
                                    name,
                                    display_name: r.try_get("display_name")?,
                                    english_name: r.try_get("english_name")?,
                                }),
                                None => None,
                            },
                            workplace_name: r.try_get("workplace_name")?,
                            ..view(r)?
                        })
                    })
                    .collect::<Result<_, sqlx::Error>>()?)
            })
        })
        .await
    }
}
