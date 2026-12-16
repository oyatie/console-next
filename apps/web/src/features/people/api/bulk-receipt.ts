// SPDX-License-Identifier: LicenseRef-Proprietary
import { session } from "@console/api";

export type BulkBatch = { id: string; count: number };

/**
 * A bulk appointment recorded on the appointments tab, waiting for the roster it changed to show its receipt. Memory
 * only, like the registration receipts: a reload forgets it, and the people stay moved. Only the account that recorded
 * it is shown it.
 */
let handed: { message: string; batches: BulkBatch[]; by: string | undefined } | null = null;

export const bulkReceipt = {
  hand: (message: string, batches: BulkBatch[]) => void (handed = { message, batches, by: session.claims?.sub }),
  peek: () => (handed?.by === session.claims?.sub ? handed : null),
  clear: () => void (handed = null),
};

/** The signed-in account, which a kept roster pick belongs to (use-roster-screen). */
export const signedInAccount = () => session.claims?.sub;
