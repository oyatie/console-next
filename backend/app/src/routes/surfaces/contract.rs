// SPDX-License-Identifier: LicenseRef-Proprietary
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfiguredRouteSurface {
    pub name: &'static str,
    pub paths: &'static [&'static str],
}

pub(super) const fn surface(
    name: &'static str,
    paths: &'static [&'static str],
) -> ConfiguredRouteSurface {
    ConfiguredRouteSurface { name, paths }
}
