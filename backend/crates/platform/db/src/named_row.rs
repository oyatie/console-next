// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose row is it: an imported row's employee number and name must be one person's. Every import
//! that books rows on people asks here, so all of them hold the same rows.
use sqlx::PgConnection;
use uuid::Uuid;

/// The person an import found for a row, and what the row itself says about them.
pub struct NamedRow<'a> {
    pub person: Uuid,
    pub number: Option<&'a str>,
    pub name: Option<&'a str>,
}

/// A row whose number or name is somebody else's, with the person that was found for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub code: &'static str,
    pub message: &'static str,
    pub name: String,
    pub number: Option<String>,
}

/// Holds each row against the person found for it: one answer per row, none when they agree. Names
/// compare as the roster import compares them: the file's composed, spaces and case aside.
///
/// # Errors
/// Returns the database error when the read fails.
pub async fn mismatches(
    tx: &mut PgConnection,
    rows: &[NamedRow<'_>],
) -> Result<Vec<Option<Mismatch>>, sqlx::Error> {
    let mut held = vec![None; rows.len()];
    let people: Vec<Uuid> = rows.iter().map(|r| r.person).collect();
    let numbers: Vec<Option<&str>> = rows.iter().map(|r| r.number).collect();
    let names: Vec<Option<&str>> = rows.iter().map(|r| r.name).collect();
    let found: Vec<(i64, bool, String, Option<String>)> = sqlx::query_as(
        r"SELECT r.n, r.number IS NOT NULL AND r.number IS DISTINCT FROM e.employee_number, e.name, e.employee_number
          FROM unnest($1::uuid[], $2::text[], $3::text[]) WITH ORDINALITY AS r(person, number, name, n)
          JOIN person_employees_current e ON e.id = r.person
          WHERE (r.number IS NOT NULL AND r.number IS DISTINCT FROM e.employee_number)
             OR lower(regexp_replace(normalize(r.name, NFC), '\s', '', 'g'))
                <> lower(regexp_replace(e.name, '\s', '', 'g'))",
    )
    .bind(&people)
    .bind(&numbers)
    .bind(&names)
    .fetch_all(tx)
    .await?;
    for (n, other_number, name, number) in found {
        let (code, message) = if other_number {
            (
                "employee_number_mismatch",
                "the employee number is not this employee's",
            )
        } else {
            ("employee_name_mismatch", "the name is not this employee's")
        };
        let row = usize::try_from(n - 1).ok().and_then(|n| held.get_mut(n));
        if let Some(row) = row {
            *row = Some(Mismatch {
                code,
                message,
                name,
                number,
            });
        }
    }
    Ok(held)
}
