//! Identifiers on the wire: canonical digits with the masked form beside them.

use console_entity_application::{DirectorView, Formatted};
use console_entity_domain::codes::DirectorRole;
use console_kernel_core::kr::{BizRegNo, CorpRegNo, PhoneE164};

pub(crate) fn fmt_brn(raw: Option<String>) -> Option<Formatted> {
    raw.and_then(|v| BizRegNo::parse(&v).ok())
        .map(|b| Formatted {
            value: b.as_str().into(),
            display: b.display(),
        })
}

pub(crate) fn fmt_crn(raw: Option<String>) -> Option<Formatted> {
    raw.and_then(|v| CorpRegNo::parse(&v).ok())
        .map(|c| Formatted {
            value: c.as_str().into(),
            display: c.display(),
        })
}

/// A number stored before the phone rule refused its length is shown as it is stored.
pub(crate) fn fmt_phone(raw: Option<String>) -> Option<Formatted> {
    raw.map(|v| match PhoneE164::parse(&v) {
        Ok(p) => Formatted {
            value: p.as_str().into(),
            display: p.display(),
        },
        Err(_) => Formatted {
            value: v.clone(),
            display: v,
        },
    })
}

/// The executives of one revision row (`director_roles/names/dates`, printed order).
pub(crate) fn directors(r: &sqlx::postgres::PgRow) -> Result<Vec<DirectorView>, sqlx::Error> {
    use sqlx::Row;
    let roles: Vec<String> = r
        .try_get::<Option<_>, _>("director_roles")?
        .unwrap_or_default();
    let names: Vec<String> = r
        .try_get::<Option<_>, _>("director_names")?
        .unwrap_or_default();
    let dates: Vec<Option<time::Date>> = r
        .try_get::<Option<_>, _>("director_dates")?
        .unwrap_or_default();
    Ok(roles
        .iter()
        .zip(names)
        .zip(dates)
        .filter_map(|((role, name), appointed_on)| {
            Some(DirectorView {
                role: DirectorRole::parse(role)?,
                name,
                appointed_on,
            })
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::fmt_phone;

    /// A mobile number stored with a digit missing stays visible, so somebody can correct it.
    #[test]
    fn a_stored_number_the_rule_now_refuses_is_still_shown() {
        let shown = |raw: &str| fmt_phone(Some(raw.into())).unwrap().display;
        assert_eq!(shown("+821012340001"), "010-1234-0001");
        assert_eq!(shown("+82101230001"), "+82101230001");
    }
}
