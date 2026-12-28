// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { whyRefused } from "../api/batch-refusal";
import type { SiteWrite } from "../api/setup-batch";

/** The workplaces' heads and codes that are not as asked, each with the server's reason if it gave one. */
export const SiteNotes = ({ writes, say, live }: { writes: (SiteWrite & { error?: unknown })[]; say: "orgBulk.import.unwritten" | "orgBulk.undoLeft.changed" | "orgBulk.undoLeft.refused"; live?: "assertive" }) =>
  writes.map((w) => (
    <Banner key={`${w.id}:${w.field}`} tone="warn" live={live} title={t(say, { name: w.name, field: w.field })}>{w.error == null ? undefined : whyRefused(w.error)}</Banner>
  ));
