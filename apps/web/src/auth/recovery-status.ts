// SPDX-License-Identifier: LicenseRef-Proprietary
import { recoveryStatus } from "@console/api/recovery";
import { read } from "../lib/query";

/** The setup screen reads it before it shows the recovery card, so the card lands with the screen. */
export const recoveryStatusRead = read("/api/v1/auth/recovery/status", recoveryStatus);
