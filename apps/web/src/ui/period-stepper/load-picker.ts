// SPDX-License-Identifier: LicenseRef-Proprietary
import { localChunk } from "../../lib/chunk-guard";
import { prefetchCalendar } from "../date/load-calendar";

let picker: Promise<typeof import("./period-picker")> | undefined;
export const loadPicker = () => picker ??= localChunk(import("./period-picker"));
/** The pointer is on the period: fetch what a press will need. */
export const prefetchPicker = (days: boolean) => {
  void loadPicker().catch(() => undefined);
  if (days) prefetchCalendar();
};
