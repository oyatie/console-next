// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's guide sheet: the few rules of the whole file, then a table that says the same
//! four things about every column. Also the colour that marks each tier on it and on the
//! roster's headers, and the help of a header and of a cell.

use console_hr_domain::import::form::{SpecColumn, example_rows};
use console_hr_domain::import::tier::{TIERS, Tier};

use super::{
    Border, EmployeeImportForm, FORM_ROWS, FormColumn, VerticalAlignmentValues, Worksheet,
    form_spec, list_of, typed,
};

/// A tier's fill: the header of each of its columns, and its cells in the guide.
pub(super) const fn tier_fill(tier: Tier) -> &'static str {
    match tier {
        Tier::Required => "FFFCE4E4",
        Tier::BeforeGoLive => "FFFFF2CC",
        Tier::Optional => "FFEDEDED",
    }
}

fn described(column: &FormColumn) -> Option<&'static SpecColumn> {
    form_spec().columns.iter().find(|c| c.key == column.key)
}

fn tier_line(tier: Tier, ko: bool) -> String {
    let words = form_spec().tiers.get(tier);
    format!("{}: {}", words.name.get(ko), words.note.get(ko))
}

/// How the column's cell is written, when its list does not already show it.
fn own_format(column: &FormColumn, ko: bool) -> Option<&'static str> {
    (described(column).and_then(|c| c.prompt.as_ref()))
        .or_else(|| (column.kind == "date").then_some(&form_spec().formats.date))
        .map(|text| text.get(ko))
}

/// What a cell says when selected: who the column is for and how it is written. Empty when the
/// column's name already says it all.
pub(super) fn cell_help(column: &FormColumn, ko: bool) -> String {
    let when = described(column).and_then(|c| c.when.as_ref());
    let lines = [when.map(|w| w.get(ko)), own_format(column, ko)];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// The header says what its colour means first, for a column a row is held or left out without.
pub(super) fn header_help(column: &FormColumn, ko: bool) -> String {
    let own = cell_help(column, ko);
    match column.tier {
        Tier::Optional => own,
        tier => [tier_line(tier, ko), own].join("\n").trim_end().to_owned(),
    }
}

/// `5001` as `5,001`.
fn grouped(number: i64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The table's cells for one column, in the head's order.
fn table_row(
    form: &EmployeeImportForm,
    column: &FormColumn,
    example: String,
    ko: bool,
) -> [String; 6] {
    let spec = form_spec();
    let again = described(column).map(|c| spec.guide.again.says(c.again).get(ko));
    let when = match (column.tier, described(column).and_then(|c| c.when.as_ref())) {
        (Tier::Optional, Some(when)) => when,
        (tier, _) => &spec.tiers.get(tier).name,
    };
    let format = own_format(column, ko).unwrap_or_else(|| {
        let formats = &spec.formats;
        let kind = [&formats.list, &formats.text][usize::from(column.options.is_empty())];
        kind.get(ko)
    });
    let values = if column.options.is_empty() && !list_of(form, column).is_empty() {
        spec.guide.listed.get(ko).to_owned()
    } else {
        let options: Vec<_> = column.options.iter().map(|o| o.value.as_str()).collect();
        options.join(", ")
    };
    [
        column.label.clone(),
        when.get(ko).to_owned(),
        format.to_owned(),
        example,
        values,
        again.unwrap_or_default().to_owned(),
    ]
}

pub(super) fn write_guide(sheet: &mut Worksheet, form: &EmployeeImportForm, ko: bool) {
    let guide = &form_spec().guide;
    typed(sheet, 0, 1, guide.title.get(ko));
    sheet.style_mut((1, 1)).font_mut().set_bold(true);
    let mut y = 2;
    for rule in &guide.rules {
        let line = (rule.get(ko))
            .replace("{people}", &grouped(form.people_limit))
            .replace("{rows}", &grouped(i64::from(FORM_ROWS) + 1));
        typed(sheet, 0, y, &line);
        y += 1;
    }
    y += 1;
    for tier in TIERS {
        typed(sheet, 0, y, &tier_line(tier, ko));
        for x in 1..=6 {
            let style = sheet.style_mut((x, y));
            style.set_background_color(tier_fill(tier));
        }
        y += 1;
    }
    y += 1;
    let head = &guide.head;
    let titles = [
        &head.column,
        &head.when,
        &head.format,
        &head.example,
        &head.values,
        &head.again,
    ];
    for (x, title) in (0..).zip(titles) {
        typed(sheet, x, y, title.get(ko));
        let style = sheet.style_mut((x + 1, y));
        style.font_mut().set_bold(true);
        let line = style.borders_mut().bottom_mut();
        line.set_border_style(Border::BORDER_THIN);
    }
    let examples = example_rows(ko);
    for (at, column) in form.columns.iter().enumerate() {
        y += 1;
        let example = (examples.iter().filter_map(|person| person.get(at)))
            .find(|text| !text.is_empty())
            .cloned()
            .unwrap_or_default();
        for (x, text) in (0..).zip(table_row(form, column, example, ko)) {
            typed(sheet, x, y, &text);
            let style = sheet.style_mut((x + 1, y));
            style.alignment_mut().set_wrap_text(true);
            style
                .alignment_mut()
                .set_vertical(VerticalAlignmentValues::Top);
            if x == 1 {
                style.set_background_color(tier_fill(column.tier));
            }
        }
    }
    y += 2;
    typed(sheet, 0, y, guide.again.title.get(ko));
    sheet.style_mut((1, y)).font_mut().set_bold(true);
    for rule in &guide.again.rules {
        y += 1;
        typed(sheet, 0, y, rule.get(ko));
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
