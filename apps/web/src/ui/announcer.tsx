import { useEffect, useState } from "react";
import { announcementForPathname, useAnnouncerRoute, type Speak } from "../lib/react/announce";

/** The one polite live region; rendered once by the shell, which binds `announce` to it. */
export function Announcer({ bind }: { bind: (say: Speak) => () => void }) {
  const { pathname, router } = useAnnouncerRoute();
  const [entry, setEntry] = useState<{ text: string; pathname: string } | null>(null);
  // Clear first so the same text twice in a row is still announced; clear when the route pathname moves.
  useEffect(() => {
    let receiptPath: string | undefined;
    const unbind = bind((text, source) => {
      const at = router.state.location.pathname;
      // No heading read replaces the receipt while the page loads under it: a page can retitle more than once as it loads.
      if (source === "route" && receiptPath === at) return;
      receiptPath = source === "route" ? undefined : at;
      setEntry(null);
      requestAnimationFrame(() => setEntry({ text, pathname: at }));
    });
    const unsub = router.subscribe("onResolved", ({ toLocation }) => {
      if (receiptPath !== toLocation.pathname) receiptPath = undefined;
      setEntry((prev) => (prev && prev.pathname !== toLocation.pathname ? null : prev));
    });
    // The user's next key or pointer action ends the hold: a page they then retitle (a view, a selection) is theirs to hear.
    const release = () => { receiptPath = undefined; };
    document.addEventListener("keydown", release, true);
    document.addEventListener("pointerdown", release, true);
    return () => {
      unbind();
      unsub();
      document.removeEventListener("keydown", release, true);
      document.removeEventListener("pointerdown", release, true);
    };
  }, [bind, router]);
  return <div role="status" className="sr-only">{announcementForPathname(entry, pathname)}</div>;
}
