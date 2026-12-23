// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use console_hr_domain::import::rrn::is_rrn_value;
use console_hr_domain::import::rrn_value::Rrn;

#[test]
fn every_accepted_rrn_spelling_is_restricted() {
    for birth in ["900101", "050101", "001001"] {
        for gender in 1..=8 {
            let digits = format!("{birth}{gender}234567");
            let mut spellings = vec![digits.clone()];
            for at in 0..=digits.len() {
                spellings.push(format!("{}-{}", &digits[..at], &digits[at..]));
            }
            if matches!(gender, 3 | 4 | 7 | 8) && birth.starts_with('0') {
                spellings.push(digits.trim_start_matches('0').into());
            }
            for spelling in spellings {
                for suffix in ["", ".0"] {
                    for whitespace in ["", " \t", "\r\n", "\u{b}", "\u{a0}"] {
                        let cell = format!("{whitespace}{spelling}{suffix}{whitespace}");
                        assert_eq!(Rrn::parse(&cell).unwrap().digits(), digits);
                        assert!(is_rrn_value(&cell));
                    }
                }
            }
        }
    }
}

#[test]
fn formatted_rrns_are_restricted_in_cells_and_text() {
    for cell in [
        "900101 1234567",
        "900101\u{a0}1234567",
        "900101\u{2003}1234567",
        "900101–1234567",
        "900101—1234567",
        "900101−1234567",
        "９００１０１－１２３４５６７",
        "９００１０１１２３４５６７.0",
        "９００１０１１—２３４５６７",
        "５０１０１３２３４５６７.0",
        "５０１０１３２３４５６７．０",
    ] {
        assert!(is_rrn_value(cell), "formatted value must be restricted");
    }
    for cell in [
        "900101 1234567",
        "900101–1234567",
        "９００１０１－１２３４５６７",
        "1 900101-1234567 2",
        "1 900101 1234567 2",
        "1 ９００１０１－１２３４５６７ 2",
    ] {
        assert!(
            is_rrn_value(&format!("확인 {cell}")),
            "embedded value must be restricted"
        );
    }
    for cell in [
        "2026000123",
        "900101–9234567",
        "19001011234567",
        "연락 확인",
    ] {
        assert!(!is_rrn_value(cell), "unrelated text must stay intact");
    }
}

/// A synthetic registration number: a made-up birth date and serial with the check digit its
/// seventh digit calls for (an alien registration number's differs from a citizen's).
fn synthetic(birth: &str, seventh: u32, serial: u32) -> String {
    let body = format!("{birth}{seventh}{serial:05}");
    let sum: u32 = (body.bytes())
        .zip([2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5])
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    let base = (11 - sum % 11) % 10;
    let check = if seventh >= 5 { (base + 2) % 10 } else { base };
    format!("{body}{check}")
}

#[test]
fn ids_written_with_any_separator_between_their_parts_are_restricted() {
    for digits in [synthetic("900101", 1, 23456), synthetic("850315", 6, 12345)] {
        let (birth, rest) = digits.split_at(6);
        let wide: String = (digits.chars())
            .map(|c| char::from_u32(0xFF10 + c.to_digit(10).unwrap()).unwrap())
            .collect();
        let (wide_birth, wide_rest) = wide.split_at(wide.char_indices().nth(6).unwrap().0);
        // Dots, slashes, underscores, a Hangul letter or a long vowel mark typed as a dash,
        // middle dots, spaced or full-width forms of each.
        // The Hangul letter is built from its code point: this file holds no Korean text.
        let letter = char::from_u32(0x3161).unwrap().to_string();
        for separator in [
            ".",
            "/",
            "_",
            letter.as_str(),
            "\u{30fc}",
            "\u{b7}",
            "\u{30fb}",
            " . ",
            " / ",
            "..",
            "\u{ff0e}",
            "\u{ff0f}",
            "\u{ff3f}",
            "~",
            ":",
            "|",
            ",",
        ] {
            for cell in [
                format!("{birth}{separator}{rest}"),
                format!("{wide_birth}{separator}{wide_rest}"),
                format!("ID {birth}{separator}{rest} (verified)"),
                // One separator anywhere, as a dash anywhere is already read.
                format!("{}{separator}{}", &digits[..4], &digits[4..]),
            ] {
                assert!(is_rrn_value(&cell), "{cell:?} must be restricted");
            }
        }
    }
    for cell in [
        "2024.01.15",
        "2026/12/16 12:34",
        "010.1234.5678",
        "123.45.67890",
        "110-123-456789",
        "1,234,567",
        "3000000.5",
        "000-00-00001",
    ] {
        assert!(!is_rrn_value(cell), "{cell:?} must stay intact");
    }
}

/// Excel keeps a number cell without its leading zeros, so a 2000-01..2000-09 birth loses three
/// and leaves 10 digits. A free-text fact never stages one. The same shape is also an employee
/// number (2024000123) or a mobile number Excel stripped (010-1345-6789), so outside free text it
/// is not read as a registration number, and a phone column keeps its numbers.
#[test]
fn ten_digit_stripped_rrns_are_never_staged_as_free_text() {
    use console_hr_domain::import::facts::read_staged;
    use console_hr_domain::import::roster_cells::import_phone;
    // 000115-4123456, and 000101-3456789 (also a stripped 010-1345-6789).
    for cell in [
        "1154123456",
        "1154123456.0",
        " 1013456789 ",
        "１１５４１２３４５６",
    ] {
        for target in [
            "register_note",
            "address",
            "personal_email",
            "emergency_contacts",
        ] {
            assert_eq!(read_staged(target, cell), None, "{target} {cell:?}");
        }
    }
    // A note that is a number of another shape is kept, and so is a contact's stripped mobile.
    assert!(read_staged("register_note", "1012345678").is_some());
    let contact = read_staged("emergency_contacts", "Avery/1013456789").unwrap();
    assert!(contact.contains("+821013456789"), "{contact}");
    assert!(!is_rrn_value("1013456789"));
    assert!(!is_rrn_value("2024000123"));
    assert_eq!(import_phone("1013456789").as_deref(), Some("+821013456789"));
}
