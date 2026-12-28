// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import { isMessageId, t } from "@console/i18n";
import { failureText } from "../../../lib/refusal";

/** A refusal of an organisation batch in its own words. */
export const batchRefusal = (code: string) => {
  const id = `orgBulk.refusal.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};
/** Why one write was refused: by the first field the server names, else by the failure as a whole. */
export const whyRefused = (error: unknown) => (error instanceof ApiError && error.errors[0] ? batchRefusal(error.errors[0].code) : undefined) ?? failureText(error, batchRefusal);
