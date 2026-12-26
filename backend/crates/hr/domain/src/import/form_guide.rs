// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's guide sheet, line by line: the few rules of the whole file, then a table that says
//! the same four things about every column. The writer lays the lines out; the reader knows them
//! again, so whatever else stands on the sheet is named.

use super::{FormColumn, SpecColumn, example_rows, form_columns, form_spec};
use crate::import::tier::{TIERS, Tier};

/// How a line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideKind {
    Text,
    Title,
    Tier(Tier),
    Head,
    Column(Tier),
}

/// One row of the guide; a blank one has no cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideLine {
    pub kind: GuideKind,
    pub cells: Vec<String>,
}

fn line(kind: GuideKind, text: &str) -> GuideLine {
    let cells = vec![text.to_owned()];
    GuideLine { kind, cells }
}

fn described(column: &FormColumn) -> Option<&'static SpecColumn> {
    form_spec().columns.iter().find(|c| c.key == column.key)
}

#[must_use]
pub fn tier_line(tier: Tier, ko: bool) -> String {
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
#[must_use]
pub fn cell_help(column: &FormColumn, ko: bool) -> String {
    let when = described(column).and_then(|c| c.when.as_ref());
    let lines = [when.map(|w| w.get(ko)), own_format(column, ko)];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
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

/// The table's cells for one column, in the head's order. `listed`: its list holds the tenant's
/// own names.
fn table_row(column: &FormColumn, example: String, listed: bool, ko: bool) -> Vec<String> {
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
    let values = if listed {
        spec.guide.listed.get(ko).to_owned()
    } else {
        let options: Vec<_> = column.options.iter().map(|o| o.value.as_str()).collect();
        options.join(", ")
    };
    vec![
        column.label.clone(),
        when.get(ko).to_owned(),
        format.to_owned(),
        example,
        values,
        again.unwrap_or_default().to_owned(),
    ]
}

/// The guide's rows from the first. `people` and `rows`: the limits its rules state; `listed`:
/// whether the form lists the tenant's own names for a column.
#[must_use]
pub fn guide_lines(
    ko: bool,
    (people, rows): (i64, i64),
    listed: &dyn Fn(&FormColumn) -> bool,
) -> Vec<GuideLine> {
    use GuideKind::{Column, Head, Text, Tier as OfTier, Title};
    let guide = &form_spec().guide;
    let blank = || GuideLine {
        kind: Text,
        cells: Vec::new(),
    };
    let head = &guide.head;
    let titles = [
        &head.column,
        &head.when,
        &head.format,
        &head.example,
        &head.values,
        &head.again,
    ];
    let mut lines = vec![line(Title, guide.title.get(ko))];
    lines.extend(guide.rules.iter().map(|rule| {
        let stated = (rule.get(ko))
            .replace("{people}", &grouped(people))
            .replace("{rows}", &grouped(rows));
        line(Text, &stated)
    }));
    lines.push(blank());
    lines.extend(TIERS.map(|tier| line(OfTier(tier), &tier_line(tier, ko))));
    lines.push(blank());
    lines.push(GuideLine {
        kind: Head,
        cells: titles.map(|title| title.get(ko).to_owned()).into(),
    });
    let examples = example_rows(ko);
    lines.extend(form_columns(ko).iter().enumerate().map(|(at, column)| {
        let example = (examples.iter().filter_map(|person| person.get(at)))
            .find(|text| !text.is_empty())
            .cloned()
            .unwrap_or_default();
        GuideLine {
            kind: Column(column.tier),
            cells: table_row(column, example, listed(column), ko),
        }
    }));
    lines.push(blank());
    lines.push(line(Title, guide.again.title.get(ko)));
    lines.extend((guide.again.rules.iter()).map(|rule| line(Text, rule.get(ko))));
    lines
}
