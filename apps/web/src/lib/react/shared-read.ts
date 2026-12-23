// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQueryClient } from "@tanstack/react-query";
import { fetchSharedRead } from "../query";

type Shared<T> = Parameters<typeof fetchSharedRead<T>>[1];

/** Reads when an action asks for it, joining the screen's own read of the same path and trying as often as that does. */
export function useSharedRead() {
  const client = useQueryClient();
  return <T>(descriptor: Shared<T>, signal: AbortSignal) =>
    fetchSharedRead(client, { retry: client.getDefaultOptions().queries?.retry as Shared<T>["retry"], ...descriptor }, signal);
}
