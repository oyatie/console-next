// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState } from "react";
import { useRouter } from "@tanstack/react-router";
import { useOnline } from "./use-online";

type Part = { preload?: () => Promise<unknown> | undefined };

/**
 * Without a line, a move to a page whose code is not here yet waits, and the page in view stays with what was typed in
 * it. Once the code is in, the move is made again, so a form opened in the meantime still asks. A later move replaces
 * it. True while one waits.
 */
export function useHeldNavigation() {
  const router = useRouter();
  const online = useOnline();
  const [held, setHeld] = useState(false);
  const latest = useRef(0);
  const ready = useRef<string>(undefined);
  useEffect(() => () => { latest.current++; }, []);
  useEffect(() => {
    if (online) return;
    return router.history.block({
      enableBeforeUnload: false,
      blockerFn: ({ action, currentLocation, nextLocation }) => {
        if (nextLocation.pathname === currentLocation.pathname) return false;
        const mine = ++latest.current;
        // Back and Forward have already moved the address.
        const parts = (action === "PUSH" || action === "REPLACE") && nextLocation.href !== ready.current
          ? router.getMatchedRoutes(nextLocation.pathname)[0].flatMap(route => (route.options.component as Part | undefined)?.preload?.() ?? []) : [];
        ready.current = undefined;
        setHeld(parts.length > 0);
        if (parts.length === 0) return false;
        void Promise.allSettled(parts).then(() => {
          if (mine !== latest.current) return;
          setHeld(false);
          ready.current = nextLocation.href;
          router.history[action === "PUSH" ? "push" : "replace"](nextLocation.href, nextLocation.state);
        });
        return true;
      },
    });
  }, [online, router]);
  return held;
}
