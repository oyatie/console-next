// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn fetch_equipment_timeline_substitutions(
    conn: &mut PgConnection,
    equipment_id: uuid::Uuid,
    audience: &console_kernel_core::BranchAudience,
) -> Result<Vec<EquipmentTimelineSubstitution>, PgRegistryError> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
        SELECT * FROM (SELECT row_number() OVER (ORDER BY sub.assigned_at DESC, sub.id DESC) AS sequence,
            sub.id                      AS id,
            sub.source_equipment_id     AS source_equipment_id,
            sub.substitute_equipment_id AS substitute_equipment_id,
            sub.assignment_location     AS assignment_location,
            sub.assigned_at             AS assigned_at,
            sub.returned_at             AS returned_at
        FROM equipment_substitutions sub
        WHERE (sub.source_equipment_id =
        "#,
    );
    builder.push_bind(equipment_id);
    builder.push(" OR sub.substitute_equipment_id = ");
    builder.push_bind(equipment_id);
    builder.push(")");
    push_branch_scope_column_filter(&mut builder, "sub.branch_id", audience.as_scope());
    builder.push(") scoped WHERE sequence <= 6 OR returned_at IS NULL ORDER BY sequence");

    let rows = builder.build().fetch_all(conn).await?;
    rows.iter()
        .map(equipment_timeline_substitution_from_row)
        .collect()
}
