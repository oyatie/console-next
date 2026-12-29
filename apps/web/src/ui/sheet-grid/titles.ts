// SPDX-License-Identifier: LicenseRef-Proprietary
import { employeeNameTitles, employeeNumberTitles } from "../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };

/** What other systems call the two columns: words read, never shown. */
export const NUMBER_TITLES: readonly string[] = employeeNumberTitles;
export const NAME_TITLES: readonly string[] = employeeNameTitles;
