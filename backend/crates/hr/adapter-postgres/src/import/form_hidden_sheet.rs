// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's hidden sheets: the lists its cells offer and the marker.

use console_platform_excel::umya_spreadsheet::{SheetStateValues, Workbook};

use super::typed;
use crate::HrError;

pub(super) fn hidden(
    book: &mut Workbook,
    name: &str,
    columns: &[Vec<String>],
) -> Result<(), HrError> {
    let sheet = book
        .new_sheet(name)
        .map_err(|_| HrError::internal("form sheet could not be added"))?;
    for (x, values) in columns.iter().enumerate() {
        let x = u32::try_from(x).map_err(|_| HrError::internal("form list too wide"))?;
        for (y, value) in values.iter().enumerate() {
            let y = u32::try_from(y).map_err(|_| HrError::internal("form list too long"))?;
            if !value.is_empty() {
                typed(sheet, x, y + 1, value);
            }
        }
    }
    sheet.set_state(SheetStateValues::VeryHidden);
    Ok(())
}
