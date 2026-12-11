// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";
import { ownRefusal } from "../../../reference/crud/present";

/** CommandError's `own` for appointing and ending heads: the server's refusals in this panel's words, else the shared end refusals. */
export const headRefusal = (code: string) => {
  const id = `org.heads.refused.${code}`;
  return isMessageId(id) ? t(id) : ownRefusal(code);
};
