// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useRef, useState } from "react";
import { useRouter } from "@tanstack/react-router";
import { useOnline } from "./use-online";

type Part = { preload?: () => Promise<unknown> | undefined };
type Move = { go: () => void };

/**
 * Without a line, a move to a page whose code is not here yet waits, and the page in view stays with what was typed in
 * it. Once the code is in, the move is made again, so a form opened in the meantime still asks; it is made as well when
 * the code cannot be had any more (`missing`), for the page then loads the new files. Whoever types on or moves
 * elsewhere has gone on: nothing takes the page away from them any more. True while a move waits.
 */
export function useHeldNavigation(missing: boolean) {
  const router = useRouter();
  const online = useOnline();
  const [held, setHeld] = useState<Move | null>(null);
  const latest = useRef<Move>(null);
  const ready = useRef<string>(undefined);
  const hold = useCallback((move: Move | null) => { latest.current = move; setHeld(move); }, []);
  useEffect(() => () => { latest.current = null; }, []);
  useEffect(() => {
    if (!held) return;
    const end = () => hold(null);
    document.addEventListener("input", end, true);
    const off = router.subscribe("onBeforeNavigate", end);
    return () => {
      document.removeEventListener("input", end, true);
      off();
    };
  }, [held, hold, router]);
  useEffect(() => { if (missing && online) held?.go(); }, [held, missing, online]);
  useEffect(() => {
    if (online) return;
    return router.history.block({
      enableBeforeUnload: false,
      blockerFn: ({ action, currentLocation, nextLocation }) => {
        if (nextLocation.pathname === currentLocation.pathname) return false;
        // Back and Forward have already moved the address.
        const parts = (action === "PUSH" || action === "REPLACE") && nextLocation.href !== ready.current
          ? router.getMatchedRoutes(nextLocation.pathname)[0].flatMap(route => (route.options.component as Part | undefined)?.preload?.() ?? []) : [];
        ready.current = undefined;
        if (parts.length === 0) return false;
        const move = { go: () => {
          if (move !== latest.current) return;
          hold(null);
          ready.current = nextLocation.href;
          router.history[action === "PUSH" ? "push" : "replace"](nextLocation.href, nextLocation.state);
        } };
        hold(move);
        void Promise.allSettled(parts).then(move.go);
        return true;
      },
    });
  }, [hold, online, router]);
  return held !== null;
}
