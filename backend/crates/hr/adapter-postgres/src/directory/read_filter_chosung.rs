// SPDX-License-Identifier: LicenseRef-Proprietary
//! Parsers for optional `employment_type` and Korean initial-consonant (`chosung`)
//! filters on `GET /api/v1/employees` and `GET /api/v1/employees/facets`.

use console_hr_domain::profile::enums::EmploymentType;
use console_hr_domain::text::normalize_enum_text;

use crate::HrError;

/// Parses comma-separated `employment_type` query values against the canonical
/// [`EmploymentType`] vocabulary.
pub(crate) fn parse_employment_types(raw: Option<String>) -> Result<Vec<String>, HrError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    raw.split(',')
        .map(|part| normalize_enum_text(part.to_owned()))
        .filter(|part| !part.is_empty())
        .map(|part| {
            EmploymentType::parse(&part)
                .map(|parsed| parsed.as_str().to_owned())
                .map_err(HrError::from_kernel)
        })
        .collect()
}

/// Maps a Korean initial consonant (Hangul Compatibility Jamo U+3131..=U+314E) to
/// its inclusive Unicode Hangul syllable code-point range `(lo, hi)`.
///
/// The 14 base consonants fold paired tense consonants (U+3132->U+3131,
/// U+3138->U+3137, U+3143->U+3142, U+3146->U+3145, U+3149->U+3148) so index-bar
/// jumps match Korean dictionary order and the console's initial-consonant rail.
pub(crate) fn parse_chosung_bounds(raw: Option<String>) -> Result<Option<(i32, i32)>, HrError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut chars = raw.chars();
    let Some(ch) = chars.next() else {
        return Ok(None);
    };
    if chars.next().is_some() {
        return Err(HrError::validation(
            "chosung must be a single Korean initial consonant",
        ));
    }
    let bounds = match u32::from(ch) {
        // Base 14 initials (folding each tense consonant into its plain sibling).
        0x3131 => (0xAC00, 0xB097), // giyeok (+ ssanggiyeok)
        0x3134 => (0xB098, 0xB2E3), // nieun
        0x3137 => (0xB2E4, 0xB77B), // digeut (+ ssangdigeut)
        0x3139 => (0xB77C, 0xB9C7), // rieul
        0x3141 => (0xB9C8, 0xBC13), // mieum
        0x3142 => (0xBC14, 0xC0AB), // bieup (+ ssangbieup)
        0x3145 => (0xC0AC, 0xC543), // siot (+ ssangsiot)
        0x3147 => (0xC544, 0xC78F), // ieung
        0x3148 => (0xC790, 0xCC27), // jieut (+ ssangjieut)
        0x314A => (0xCC28, 0xCE73), // chieut
        0x314B => (0xCE74, 0xD0BF), // kieuk
        0x314C => (0xD0C0, 0xD30B), // tieut
        0x314D => (0xD30C, 0xD557), // pieup
        0x314E => (0xD558, 0xD7A3), // hieut
        // Individual tense initials when requested explicitly.
        0x3132 => (0xAE4C, 0xB097), // ssanggiyeok
        0x3138 => (0xB530, 0xB77B), // ssangdigeut
        0x3143 => (0xBE60, 0xC0AB), // ssangbieup
        0x3146 => (0xC2F8, 0xC543), // ssangsiot
        0x3149 => (0xC9DC, 0xCC27), // ssangjieut
        _ => {
            return Err(HrError::validation(
                "chosung must be a Korean initial consonant (U+3131..U+314E)",
            ));
        }
    };
    Ok(Some(bounds))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn jamo(code: u32) -> String {
        char::from_u32(code).unwrap().to_string()
    }

    fn matches(chosung_cp: u32, syllable_cp: u32) -> bool {
        let (lo, hi) = parse_chosung_bounds(Some(jamo(chosung_cp)))
            .unwrap()
            .unwrap();
        let first = i32::try_from(syllable_cp).unwrap();
        (lo..=hi).contains(&first)
    }

    #[test]
    fn base_chosung_bounds_cover_entire_hangul_syllable_block_without_gaps() {
        let base = [
            0x3131, 0x3134, 0x3137, 0x3139, 0x3141, 0x3142, 0x3145, 0x3147, 0x3148, 0x314A, 0x314B,
            0x314C, 0x314D, 0x314E,
        ];
        let mut expected_lo = 0xAC00;
        for cp in base {
            let (lo, hi) = parse_chosung_bounds(Some(jamo(cp))).unwrap().unwrap();
            assert_eq!(lo, expected_lo, "gap or overlap at U+{cp:04X}");
            assert!(hi >= lo);
            expected_lo = hi + 1;
        }
        assert_eq!(expected_lo - 1, 0xD7A3);
    }

    #[test]
    fn chosung_bounds_match_korean_syllables_including_tense_consonants() {
        assert!(matches(0x3131, 0xAE40));
        assert!(matches(0x3131, 0xAE4C));
        assert!(!matches(0x3131, 0xB098));
        assert!(matches(0x3134, 0xB098));
        assert!(matches(0x3142, 0xBC15));
        assert!(matches(0x3145, 0xC30D));
        assert!(matches(0x314E, 0xD64D));
        assert!(!matches(0x3131, u32::from('A')));
        assert!(parse_chosung_bounds(Some("A".to_owned())).is_err());
        assert!(parse_chosung_bounds(Some(format!("{}{}", jamo(0x3131), jamo(0x3134)))).is_err());
    }

    #[test]
    fn employment_type_parses_comma_separated_known_values_and_rejects_unknown() {
        assert_eq!(
            parse_employment_types(Some("regular, PART_TIME".to_owned())).unwrap(),
            vec!["REGULAR".to_owned(), "PART_TIME".to_owned()]
        );
        assert!(parse_employment_types(None).unwrap().is_empty());
        assert!(parse_employment_types(Some("CONTRACT,UNKNOWN_TYPE".to_owned())).is_err());
    }
}
