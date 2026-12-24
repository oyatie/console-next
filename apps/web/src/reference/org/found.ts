// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";

/** What a change's check informs of. */
export type Found = components["schemas"]["OrgChangePreflightWarning"][];

/** A receipt: what was done, then what the check informs of. */
export const foundText = (message: string, found: Found = []) =>
  [message, ...found.map((x) => [`orgChange.preflight.code.${x.code}`].filter(isMessageId).map((id) => t(id, { count: x.count ?? 0 }))).flat()].join(" · ");
