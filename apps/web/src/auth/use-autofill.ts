// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useRef } from "react";
import { loginWithPasskey, passkeyAutofill } from "@console/api";
import { autofillPaused } from "./sign-in-id";

/**
 * The browser's passkey autofill on the sign-in ID field (LS-C38, decisions #33): one conditional request from mount,
 * renewed before its ceremony expires, aborted before any modal ceremony (a pending one makes the next fail). Not
 * started after a sign-out or a failed sign-in in this tab (auth/sign-in-id.ts) until the next sign-in.
 */
export function useAutofill(signedIn: () => Promise<void>, setBusy: (busy: boolean) => void) {
  const pending = useRef<AbortController | null>(null);
  // Set once a modal ceremony starts or the screen leaves: a start still awaiting the feature check then stays out.
  const stopped = useRef(false);
  const cancel = () => {
    pending.current?.abort();
    pending.current = null;
  };
  const start = useRef(async () => {
    if (pending.current || !(await passkeyAutofill()) || stopped.current || pending.current) return;
    const ctl = (pending.current = new AbortController());
    let renew: ReturnType<typeof setTimeout> | undefined;
    const onStart = (renewIn: number | null) => {
      if (renewIn !== null) renew = setTimeout(() => (cancel(), void start.current()), renewIn);
    };
    let asserted = false;
    const onAsserted = () => {
      asserted = true;
      clearTimeout(renew);
      setBusy(true);
    };
    try {
      await loginWithPasskey({ mediation: "conditional", signal: ctl.signal, onStart, onAsserted });
      await signedIn();
    } catch (e) {
      void e;
      // Conditional autofill is passive: failures are never displayed as error banners (issue #44).
    } finally {
      clearTimeout(renew);
      if (asserted) setBusy(false);
      if (pending.current === ctl) pending.current = null;
    }
  });
  const stop = useCallback(() => {
    stopped.current = true;
    pending.current?.abort();
    pending.current = null;
  }, []);
  useEffect(() => {
    stopped.current = false;
    if (!autofillPaused()) void start.current();
    return stop;
  }, [stop]);
  return stop;
}
