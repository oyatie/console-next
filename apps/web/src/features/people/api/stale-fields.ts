// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";

/** The fields a colleague changed first, where the page itself found them (changed-since.ts). The server's plain refusal
 * lists the keys of its newest audit line instead: not the record's names, and silent on an earlier change. */
export const staleFields = (e: unknown): readonly string[] => (e instanceof ApiError && e.code === "stale_revision" ? e.lastChange?.fields ?? [] : []);
