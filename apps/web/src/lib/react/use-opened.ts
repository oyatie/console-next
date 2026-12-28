// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { readsAreStale } from "./command";

/**
 * The version a form may save over. `shown` is the value the form changes, as the screen reads it now. While it is
 * still the one the form opened on, that is the live version, so a colleague's change to something else is no conflict.
 * Once somebody has changed it, it is the version the form opened on, which the server refuses. `refused` goes to
 * `mutate`'s `onError`: whoever has been told presses again to go over the value on screen by then.
 */
export function useOpenedAt<V>(shown: unknown, version: V) {
  const text = JSON.stringify(shown);
  const [opened, setOpened] = useState<{ text: string | undefined; version: V } | null>({ text, version });
  return {
    at: !opened || text === opened.text ? version : opened.version,
    /** For a form that stays mounted while closed: it opens on what the screen reads now. */
    reopen: () => setOpened({ text, version }),
    refused: (error: unknown) => void (readsAreStale(error) && setOpened(null)),
  };
}
