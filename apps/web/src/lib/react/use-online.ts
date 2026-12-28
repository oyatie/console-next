// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { lineAway } from "../chunk-guard";

const subscribe = (on: () => void) => {
  window.addEventListener("online", on);
  window.addEventListener("offline", on);
  const off = lineAway.subscribe(on);
  return () => {
    off();
    window.removeEventListener("online", on);
    window.removeEventListener("offline", on);
  };
};

/** A working line to the server: keep loaded data and drafts visible while there is none. */
export const useOnline = () => useSyncExternalStore(subscribe, () => navigator.onLine && !lineAway.get(), () => true);
