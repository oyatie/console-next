// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose row is it: an imported row's employee number and name must be one person's. Every import
//! that books rows on people asks here, so all of them hold the same rows.
use unicode_normalization::UnicodeNormalization;

/// A person's number and name, as an imported row says them or as they are on file.
#[derive(Debug, Clone, Copy)]
pub struct Named<'a> {
    pub number: Option<&'a str>,
    pub name: Option<&'a str>,
}

/// Why a row is not about the person found for it, as a code and a message: its number or its name
/// is somebody else's. A detail the row leaves out says nothing.
#[must_use]
pub fn mismatch(row: Named<'_>, on_file: Named<'_>) -> Option<(&'static str, &'static str)> {
    if row.number.is_some() && row.number != on_file.number {
        return Some((
            "employee_number_mismatch",
            "the employee number is not this employee's",
        ));
    }
    let other = row.name.is_some() && row.name.map(compared) != on_file.name.map(compared);
    other.then_some(("employee_name_mismatch", "the name is not this employee's"))
}

/// A name as it is compared: composed, in lower case, without spaces and characters that take no
/// width. Not left to the database, whose language setting decides what a space is there.
fn compared(name: &str) -> String {
    let shown = |c: &char| {
        !c.is_whitespace() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}')
    };
    let composed: String = name.chars().filter(shown).nfc().collect();
    composed.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(row: (Option<&str>, Option<&str>), on_file: (&str, &str)) -> Option<&'static str> {
        let row = Named {
            number: row.0,
            name: row.1,
        };
        let on_file = Named {
            number: Some(on_file.0),
            name: Some(on_file.1),
        };
        mismatch(row, on_file).map(|(code, _)| code)
    }

    #[test]
    fn a_name_is_the_same_however_it_was_typed() {
        // On file composed, and with the accent as a character of its own.
        for on_file in ["Ren\u{E9} Han", "Rene\u{301} Han"] {
            for typed in [
                "Ren\u{E9} Han",
                "Rene\u{301} Han",
                "RENE\u{301}HAN",
                "Ren\u{E9}\u{3000}Han",
                "Ren\u{E9}\u{A0}Han",
                "Ren\u{E9}\u{200B}Han",
                "\u{FEFF}Rene\u{200D}\u{301}  Han\t",
            ] {
                let row = (Some("K001"), Some(typed));
                assert_eq!(code(row, ("K001", on_file)), None, "{typed:?} {on_file:?}");
            }
        }
    }

    #[test]
    fn a_row_with_a_detail_of_somebody_else_is_held() {
        let on_file = ("K001", "Ren\u{E9} Han");
        let name = Some("employee_name_mismatch");
        let number = Some("employee_number_mismatch");
        for (row, held) in [
            ((Some("K001"), Some("Rene Han")), name),
            ((None, Some("Yoo Jin")), name),
            ((Some("K001"), Some("Ren\u{E9} Han Jr")), name),
            ((Some("K002"), Some("Ren\u{E9} Han")), number),
            ((Some("K002"), None), number),
            ((Some("K001"), None), None),
            ((None, None), None),
        ] {
            assert_eq!(code(row, on_file), held, "{row:?}");
        }
        // Nobody's number is on file, so a number in the row is somebody else's.
        let row = Named {
            number: Some("K001"),
            name: None,
        };
        let unnumbered = Named {
            number: None,
            name: Some("Yoo Jin"),
        };
        assert!(mismatch(row, unnumbered).is_some());
    }
}
