// SPDX-License-Identifier: LicenseRef-Proprietary
import { session } from "@console/api";

/** Lines for the bulk appointment sheet, as it reads a paste: employee number, new unit or position, name. */
export type BulkDraft = { paste: string; kind: "TRANSFER" | "PROMOTE" };

/**
 * A bulk appointment another screen filled in, waiting for the sheet to open. Memory only: it names people, so it never
 * goes into an address, and a reload forgets it. Only the account that made it is shown it.
 */
let handed: (BulkDraft & { by: string | undefined }) | null = null;

export const bulkDraft = {
  hand: (draft: BulkDraft) => void (handed = { ...draft, by: session.claims?.sub }),
  peek: () => (handed && handed.by === session.claims?.sub ? handed : null),
  clear: () => void (handed = null),
};
