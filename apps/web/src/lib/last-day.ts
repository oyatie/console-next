// SPDX-License-Identifier: LicenseRef-Proprietary
import { fmtDate } from "@console/i18n/format";

/** The last calendar day before an instant that ends a period: midnight belongs to the day after. */
export const lastDay = (end: number | string) => fmtDate(new Date(new Date(end).getTime() - 1).toISOString());
