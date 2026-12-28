// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";

/** A colleague's change as the page itself found it (changed-since.ts). The server's plain refusal tells its newest audit
 * line on this person instead: a file applied over many people leaves none there, so the name and time can be an older one's. */
export const foundChange = (e: unknown) => (e instanceof ApiError && e.code === "stale_revision" ? e.lastChange : undefined);
/** The fields it was about. */
export const staleFields = (e: unknown): readonly string[] => foundChange(e)?.fields ?? [];
