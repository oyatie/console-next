// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's instructions sheet, and the colour that marks each tier on it and on
//! the roster's headers.

use console_hr_domain::import::tier::{TIERS, Tier};

use super::{EmployeeImportForm, HrError, SpecLine, Worksheet, form_spec, typed};

/// A tier's fill: the header of each of its columns, and its line in the guide.
pub(super) const fn tier_fill(tier: Tier) -> &'static str {
    match tier {
        Tier::Required => "FFFCE4E4",
        Tier::BeforeGoLive => "FFFFF2CC",
        Tier::Optional => "FFEDEDED",
    }
}

/// What a column's header and cells say when selected: its tier, then its own help.
pub(super) fn column_help(tier: Tier, own: Option<&str>, ko: bool) -> String {
    let words = form_spec().tiers.get(tier);
    let help = format!("{}: {}", words.name.get(ko), words.note.get(ko));
    own.map_or_else(|| help.clone(), |own| format!("{help}\n{own}"))
}

pub(super) fn write_guide(
    guide: &mut Worksheet,
    form: &EmployeeImportForm,
    ko: bool,
) -> Result<(), HrError> {
    let spec = form_spec();
    let lines = if ko {
        &spec.instructions.ko
    } else {
        &spec.instructions.en
    };
    // With a name list empty, the guide asks for each name as the console registers it.
    let listed = [&form.units, &form.companies, &form.workplaces]
        .iter()
        .all(|names| !names.is_empty());
    let mut y = 0;
    let mut put = |text: &str, fill: Option<&str>| {
        y += 1;
        typed(guide, 0, y, text);
        let style = guide.style_mut((1, y));
        style.alignment_mut().set_wrap_text(true);
        if let Some(fill) = fill {
            style.set_background_color(fill);
        }
    };
    for line in lines {
        match line {
            SpecLine::Plain(line) => put(line, None),
            SpecLine::Lists { listed: line, .. } if listed => put(line, None),
            SpecLine::Lists { unlisted, .. } => put(unlisted, None),
            SpecLine::Tiers { tiers } => {
                put(tiers, None);
                for tier in TIERS {
                    let words = spec.tiers.get(tier);
                    let labels: Vec<&str> = (form.columns.iter())
                        .filter(|c| c.tier == tier)
                        .map(|c| c.label.as_str())
                        .collect();
                    let (name, note) = (words.name.get(ko), words.note.get(ko));
                    let text = format!("{name}: {}. {note}", labels.join(", "));
                    put(&text, Some(tier_fill(tier)));
                }
            }
        }
    }
    if y == 0 {
        return Err(HrError::internal("the form has no instructions"));
    }
    guide.style_mut((1, 1)).font_mut().set_bold(true);
    guide.column_dimension_mut("A").set_width(110.0);
    Ok(())
}
