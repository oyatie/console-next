// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import { isMessageId, t } from "@console/i18n";
import { failureText } from "../../../lib/refusal";
import { Banner } from "../../../ui/banner/banner";
import type { SiteWrite } from "../api/setup-batch";

/** A refusal of an organisation batch in its own words. */
export const batchRefusal = (code: string) => {
  const id = `orgBulk.refusal.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};
const whyRefused = (error: unknown) => (error instanceof ApiError && error.errors[0] ? batchRefusal(error.errors[0].code) : undefined) ?? failureText(error, batchRefusal);

/** The workplaces' heads and codes that are not as asked, each with the server's reason if it gave one. */
export const SiteNotes = ({ writes, say, live }: { writes: (SiteWrite & { error?: unknown })[]; say: "orgBulk.import.unwritten" | "orgBulk.undoLeft.changed" | "orgBulk.undoLeft.refused"; live?: "assertive" }) =>
  writes.map((w) => (
    <Banner key={`${w.id}:${w.field}`} tone="warn" live={live} title={t(say, { name: w.name, field: w.field })}>{w.error == null ? undefined : whyRefused(w.error)}</Banner>
  ));
