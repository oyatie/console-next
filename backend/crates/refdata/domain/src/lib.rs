// SPDX-License-Identifier: LicenseRef-Proprietary
//! One entry of an official list, and the lists whose entries other contexts judge by.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod bank;

use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Code {
    pub code: &'static str,
    pub label: &'static str,
    pub parent_label: Option<&'static str>,
    /// Other names it is known by, those it was renamed from included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<&'static str>>,
    /// Names of the institutions merged into it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub former: Option<Vec<&'static str>>,
    /// Codes that were given to it or to those merged into it, and are no bank of the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_codes: Option<Vec<&'static str>>,
    /// The code of every institution whose own name ends so, such as each savings bank.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_with: Option<Vec<&'static str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_url: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abstract_workplace: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub biz_kinds: Option<Vec<&'static str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_office: Option<bool>,
}
