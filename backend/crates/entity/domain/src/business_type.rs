//! Business type and business item as printed on a business registration
//! certificate, with an optional KSIC code.

use serde::{Deserialize, Serialize};

use crate::legal_entity::{CodeInput, CodeRef, code_ref};
use crate::refusal::{INVALID_OPTION, Issues, OUT_OF_RANGE, REQUIRED};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BusinessTypeInput {
    pub is_main: Option<bool>,
    pub sector: Option<String>,
    pub item: Option<String>,
    pub nts_code: Option<String>,
    pub ksic: Option<CodeInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BusinessType {
    pub is_main: bool,
    pub sector_as_printed: String,
    pub item_as_printed: String,
    pub nts_code: Option<String>,
    pub ksic: Option<CodeRef>,
}

/// The rows as printed. In a `draft` certificate a row may hold only one of its two names (the
/// other stays blank) and an empty row is left out.
pub(crate) fn business_types(
    is: &mut Issues,
    raw: &[BusinessTypeInput],
    draft: bool,
) -> Vec<BusinessType> {
    if raw.is_empty() {
        if draft {
            return Vec::new();
        }
        is.push("business_types", REQUIRED);
        return Vec::new();
    }
    if raw.len() > 50 {
        is.push("business_types", OUT_OF_RANGE);
        return Vec::new();
    }
    if raw.iter().filter(|t| t.is_main == Some(true)).count() != 1 {
        is.push("business_types", "exactly_one_main");
    }
    raw.iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let p = |f: &str| format!("business_types[{i}].{f}");
            let sector = is.text(&p("sector"), t.sector.as_deref(), 100, !draft);
            let item = is.text(&p("item"), t.item.as_deref(), 200, !draft);
            let nts_code = t
                .nts_code
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty());
            if nts_code.is_some_and(|c| c.len() != 6 || !c.bytes().all(|b| b.is_ascii_digit())) {
                is.push(p("nts_code"), INVALID_OPTION);
            }
            let ksic = t
                .ksic
                .as_ref()
                .and_then(|k| code_ref(is, &p("ksic"), k, item.as_deref()));
            if sector.is_none() && item.is_none() {
                return None;
            }
            Some(BusinessType {
                is_main: t.is_main == Some(true),
                sector_as_printed: sector.unwrap_or_default(),
                item_as_printed: item.unwrap_or_default(),
                nts_code: nts_code.map(str::to_owned),
                ksic,
            })
        })
        .collect()
}
