// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) fn load_workbook(bytes: &[u8]) -> Workbook {
    umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(bytes), true)
        .expect("exported workbook should be readable")
}

pub(super) fn sheet<'a>(book: &'a Workbook, name: &str) -> &'a Worksheet {
    book.sheet_by_name(name)
        .unwrap_or_else(|err| panic!("sheet {name} should exist: {err}"))
}

pub(super) fn cell_value(ws: &Worksheet, col: u32, row: u32) -> String {
    ws.cell((col, row))
        .map(|cell| cell.value().to_string())
        .unwrap_or_default()
}
