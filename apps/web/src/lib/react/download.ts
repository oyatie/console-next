// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMutation } from "@tanstack/react-query";
import { saveFile } from "../download";

/**
 * A press that takes a file out, saved or printed by `take`. It is a read, not a command: a failed one left nothing
 * unsettled, so the next press simply asks again. Show `error` with `<CommandError read>`; `reset` forgets a failure
 * that no longer belongs to what is on screen.
 */
export function useExport<I>(take: (input: I) => Promise<void>) {
  const { mutate, isPending, error, reset } = useMutation({ mutationFn: take });
  return { start: (input: I) => mutate(input), isPending, error, reset };
}

/** A button that saves a file the server or the page makes, under `name`. `onSaved` runs once it is saved. */
export function useDownload(read: () => Promise<Blob>, name: string, onSaved?: () => void) {
  const { start, ...rest } = useExport<undefined>(async () => {
    saveFile(await read(), name);
    onSaved?.();
  });
  return { ...rest, start: () => start(undefined) };
}
