// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Cursor;

use calamine::{Xlsx, XlsxError};

use super::{check_dimensions, open_xlsx_guarded, scan_zip, verify_archive_manifest};
use crate::guard::{WorkbookCaps, codes};
use crate::read_first_sheet_bounded;

const CAPS: WorkbookCaps = WorkbookCaps {
    max_upload_bytes: 8 * 1024 * 1024,
    max_entries: 128,
    max_expanded_bytes: 32 * 1024 * 1024,
    max_ratio: 100,
    max_rows: 10_001,
    max_cols: 64,
    max_grid_cells: 640_064,
    max_cells: 200_000,
};

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, body) in entries {
        let offset = u32::try_from(out.len()).unwrap();
        let len = u32::try_from(body.len()).unwrap();
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).unwrap();

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(body);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn minimal_xlsx() -> Vec<u8> {
    let workbook = br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
    let sheet = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dimension ref="A1:A1"/>
  <sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>ok</t></is></c></row></sheetData>
</worksheet>"#;
    build_zip(&[
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/worksheets/sheet1.xml", sheet),
    ])
}

#[test]
fn rejects_eocd_with_nonzero_disk_fields_or_comment_past_eof() {
    let base = minimal_xlsx();
    assert!(check_dimensions(&base, &CAPS).is_ok());

    // Appended trailing EOCD with nonzero disk number pointing to a tiny fake directory.
    let mut appended_disk = base.clone();
    let fake_cd_offset = u32::try_from(appended_disk.len()).unwrap();
    let fake_local = 0u32;
    let fake_name = b"fake.txt";
    let mut fake_cd = Vec::new();
    fake_cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    fake_cd.extend_from_slice(&20u16.to_le_bytes());
    fake_cd.extend_from_slice(&20u16.to_le_bytes());
    fake_cd.extend_from_slice(&0u16.to_le_bytes());
    fake_cd.extend_from_slice(&0u16.to_le_bytes());
    fake_cd.extend_from_slice(&[0u8; 8]);
    fake_cd.extend_from_slice(&0u32.to_le_bytes());
    fake_cd.extend_from_slice(&0u32.to_le_bytes());
    fake_cd.extend_from_slice(&u16::try_from(fake_name.len()).unwrap().to_le_bytes());
    fake_cd.extend_from_slice(&[0u8; 10]);
    fake_cd.extend_from_slice(&fake_local.to_le_bytes());
    fake_cd.extend_from_slice(fake_name);
    let fake_cd_size = u32::try_from(fake_cd.len()).unwrap();
    appended_disk.extend_from_slice(&fake_cd);
    appended_disk.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    appended_disk.extend_from_slice(&1u16.to_le_bytes()); // nonzero disk number
    appended_disk.extend_from_slice(&0u16.to_le_bytes());
    appended_disk.extend_from_slice(&1u16.to_le_bytes());
    appended_disk.extend_from_slice(&1u16.to_le_bytes());
    appended_disk.extend_from_slice(&fake_cd_size.to_le_bytes());
    appended_disk.extend_from_slice(&fake_cd_offset.to_le_bytes());
    appended_disk.extend_from_slice(&0u16.to_le_bytes());

    assert_eq!(scan_zip(&appended_disk, &CAPS), Err(codes::CORRUPT));
    assert_eq!(check_dimensions(&appended_disk, &CAPS), Err(codes::CORRUPT));
    assert_eq!(
        read_first_sheet_bounded(&appended_disk, CAPS)
            .unwrap_err()
            .code(),
        codes::CORRUPT
    );

    // Appended trailing EOCD whose declared comment length runs past EOF.
    let mut comment_past_eof = base.clone();
    let eocd_at = comment_past_eof.len();
    comment_past_eof.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    comment_past_eof.extend_from_slice(&0u16.to_le_bytes());
    comment_past_eof.extend_from_slice(&0u16.to_le_bytes());
    comment_past_eof.extend_from_slice(&0u16.to_le_bytes());
    comment_past_eof.extend_from_slice(&0u16.to_le_bytes());
    comment_past_eof.extend_from_slice(&0u32.to_le_bytes());
    comment_past_eof.extend_from_slice(&u32::try_from(eocd_at).unwrap().to_le_bytes());
    comment_past_eof.extend_from_slice(&64u16.to_le_bytes()); // comment past EOF

    assert_eq!(scan_zip(&comment_past_eof, &CAPS), Err(codes::CORRUPT));
    assert_eq!(
        check_dimensions(&comment_past_eof, &CAPS),
        Err(codes::CORRUPT)
    );

    // Trailing bytes after a valid EOCD with comment_len == 0.
    let mut trailing = base.clone();
    trailing.extend_from_slice(b"extra");
    assert_eq!(scan_zip(&trailing, &CAPS), Err(codes::CORRUPT));

    // Nonzero cd_start_disk field in the EOCD.
    let mut bad_cd_disk = base.clone();
    let end = bad_cd_disk.len() - 22;
    bad_cd_disk[end + 6..end + 8].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(scan_zip(&bad_cd_disk, &CAPS), Err(codes::CORRUPT));

    // Mismatched entries_on_disk vs total entries.
    let mut mismatched_counts = base.clone();
    let end = mismatched_counts.len() - 22;
    mismatched_counts[end + 8..end + 10].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(scan_zip(&mismatched_counts, &CAPS), Err(codes::CORRUPT));
}

#[test]
fn rejects_central_directory_size_and_walk_boundary_mismatches() {
    let base = minimal_xlsx();
    let end = base.len() - 22;

    // Declared cd_size shorter than distance to EOCD.
    let mut short_cd_size = base.clone();
    let cd_size = u32::from_le_bytes(short_cd_size[end + 12..end + 16].try_into().unwrap());
    short_cd_size[end + 12..end + 16].copy_from_slice(&(cd_size - 4).to_le_bytes());
    assert_eq!(scan_zip(&short_cd_size, &CAPS), Err(codes::CORRUPT));

    // Walk stops early: total = 2 while cd_size still reaches EOCD over 3 CD entries.
    let mut early_walk = base.clone();
    early_walk[end + 8..end + 10].copy_from_slice(&2u16.to_le_bytes());
    early_walk[end + 10..end + 12].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(scan_zip(&early_walk, &CAPS), Err(codes::CORRUPT));

    // Gap bytes between the central directory and EOCD.
    let mut gap = base[..end].to_vec();
    gap.extend_from_slice(&[0u8; 8]);
    gap.extend_from_slice(&base[end..]);
    assert_eq!(scan_zip(&gap, &CAPS), Err(codes::CORRUPT));
}

#[test]
fn verifies_opened_zip_archive_entries_match_guarded_directory() {
    let expected: &[(&[u8], u64)] = &[
        (b"xl/workbook.xml", 120),
        (b"xl/worksheets/sheet1.xml", 240),
    ];
    let matching = vec![
        (b"xl/workbook.xml".to_vec(), 120),
        (b"xl/worksheets/sheet1.xml".to_vec(), 240),
    ];
    assert_eq!(verify_archive_manifest(expected, &matching), Ok(()));

    // Extra entry in archive.
    let mut extra = matching.clone();
    extra.push((b"xl/sharedStrings.xml".to_vec(), 1024));
    assert_eq!(
        verify_archive_manifest(expected, &extra),
        Err(codes::CORRUPT)
    );

    // Different entry name.
    let mut wrong_name = matching.clone();
    wrong_name[1].0 = b"xl/worksheets/sheet2.xml".to_vec();
    assert_eq!(
        verify_archive_manifest(expected, &wrong_name),
        Err(codes::CORRUPT)
    );

    // Different uncompressed size.
    let mut wrong_size = matching;
    wrong_size[1].1 = 999_999;
    assert_eq!(
        verify_archive_manifest(expected, &wrong_size),
        Err(codes::CORRUPT)
    );

    // Duplicate central-directory names cause ZipArchive manifest check to reject.
    let dup = build_zip(&[
        ("xl/workbook.xml", b"<workbook/>"),
        ("xl/workbook.xml", b"<workbook/>"),
    ]);
    assert!(scan_zip(&dup, &CAPS).is_ok());
    assert_eq!(check_dimensions(&dup, &CAPS), Err(codes::CORRUPT));

    // Post-open callback on Xlsx::open_with_zip_check rejects a mismatched manifest before reading parts.
    let valid = minimal_xlsx();
    assert!(open_xlsx_guarded(&valid, &CAPS).is_ok());
    let mismatch = Xlsx::open_with_zip_check(Cursor::new(valid.as_slice()), |opened| {
        let wrong_expected: &[(&[u8], u64)] = &[(b"xl/workbook.xml", 1)];
        verify_archive_manifest(wrong_expected, opened)
            .map_err(|_| XlsxError::Unexpected("manifest mismatch"))
    });
    assert!(mismatch.is_err());
}
