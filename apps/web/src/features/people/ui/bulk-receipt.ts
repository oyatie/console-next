// SPDX-License-Identifier: LicenseRef-Proprietary
export type BulkBatch = { id: string; count: number };

/**
 * A bulk appointment recorded on the appointments tab, waiting for the roster it changed to show its receipt. Memory
 * only, like the registration receipts: a reload forgets it, and the people stay moved.
 */
let handed: { message: string; batch: BulkBatch } | null = null;

export const bulkReceipt = {
  hand: (message: string, batch: BulkBatch) => void (handed = { message, batch }),
  peek: () => handed,
  clear: () => void (handed = null),
};
