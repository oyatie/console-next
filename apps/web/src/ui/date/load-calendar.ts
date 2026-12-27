// SPDX-License-Identifier: LicenseRef-Proprietary
import { localChunk } from "../../lib/chunk-guard";

let calendar: Promise<typeof import("./date-calendar")> | undefined;
export const loadCalendar = () => calendar ??= localChunk(import("./date-calendar"));
// Speculative loads must not reload a form or reject outside its local boundary.
export const prefetchCalendar = () => { void loadCalendar().catch(() => undefined); };
