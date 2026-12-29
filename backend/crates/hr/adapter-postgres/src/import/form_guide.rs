// SPDX-License-Identifier: LicenseRef-Proprietary
//! How the form's guide sheet is drawn, the colour that marks each tier on it and on the roster's
//! headers, and the help of a header.

use console_hr_domain::import::form::{GuideKind, cell_help, guide_lines, tier_line};
use console_hr_domain::import::tier::Tier;

use super::{
    Border, EmployeeImportForm, FORM_ROWS, FormColumn, VerticalAlignmentValues, Worksheet, list_of,
    typed,
};

/// A tier's fill: the header of each of its columns, and its cells in the guide.
pub(super) const fn tier_fill(tier: Tier) -> &'static str {
    match tier {
        Tier::Required => "FFFCE4E4",
        Tier::BeforeGoLive => "FFFFF2CC",
        Tier::Optional => "FFEDEDED",
    }
}

/// The header says what its colour means first, for a column a row is held or left out without.
pub(super) fn header_help(column: &FormColumn, ko: bool) -> String {
    let own = cell_help(column, ko);
    match column.tier {
        Tier::Optional => own,
        tier => [tier_line(tier, ko), own].join("\n").trim_end().to_owned(),
    }
}

pub(super) fn write_guide(sheet: &mut Worksheet, form: &EmployeeImportForm, ko: bool) {
    let limits = (form.people_limit, i64::from(FORM_ROWS) + 1);
    let listed =
        |column: &FormColumn| column.options.is_empty() && !list_of(form, column).is_empty();
    for (y, line) in (1..).zip(guide_lines(ko, limits, &listed)) {
        for (x, text) in (0..).zip(&line.cells) {
            typed(sheet, x, y, text);
            let style = sheet.style_mut((x + 1, y));
            match line.kind {
                GuideKind::Title => {
                    style.font_mut().set_bold(true);
                }
                GuideKind::Head => {
                    style.font_mut().set_bold(true);
                    let below = style.borders_mut().bottom_mut();
                    below.set_border_style(Border::BORDER_THIN);
                }
                GuideKind::Column(tier) => {
                    let alignment = style.alignment_mut();
                    alignment.set_wrap_text(true);
                    alignment.set_vertical(VerticalAlignmentValues::Top);
                    if x == 1 {
                        style.set_background_color(tier_fill(tier));
                    }
                }
                GuideKind::Text | GuideKind::Tier(_) => {}
            }
        }
        if let GuideKind::Tier(tier) = line.kind {
            for x in 1..=6 {
                (sheet.style_mut((x, y))).set_background_color(tier_fill(tier));
            }
        }
    }
    for (letter, width) in [
        ("A", 24.0),
        ("B", 32.0),
        ("C", 42.0),
        ("D", 26.0),
        ("E", 48.0),
        ("F", 26.0),
    ] {
        sheet.column_dimension_mut(letter).set_width(width);
    }
}
