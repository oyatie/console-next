// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMutation } from "@tanstack/react-query";
import { saveFile } from "../download";

/**
 * A button that saves a file the server or the page makes, under `name`. It is a read, not a command: a failed one left
 * nothing unsettled, so the next press simply asks again. Show `error` with `<CommandError read>`.
 */
export function useDownload(read: () => Promise<Blob>, name: string) {
  const { mutate, isPending, error } = useMutation({ mutationFn: async () => saveFile(await read(), name) });
  return { start: () => mutate(), isPending, error };
}
