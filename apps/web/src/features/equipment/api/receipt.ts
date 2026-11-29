// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";

/** The command journal confirmed application after the original response was lost. */
export type Confirmed<T> = { applied: true; key: string } | { applied: false; value: T };
export async function confirmed<T>(key: string, send: () => Promise<T>): Promise<Confirmed<T>> {
  try {
    return { applied: false, value: await send() };
  } catch (error) {
    if (error instanceof ApiError && error.status === 409 && error.code === "command_applied")
      return { applied: true, key };
    throw error;
  }
}
