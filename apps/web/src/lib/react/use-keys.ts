// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useLayoutEffect, useRef } from "react";
import { pick, type KeyId } from "../pure/keys";
import { editable } from "../editable";
import { singleKeysOn } from "../prefs";

/**
 * Binds the screen's shortcuts from the keymap. One guard for all of them: a key the input method is composing is left
 * alone; a field keeps its keys unless the binding says otherwise; a page key waits while a dialog is open unless it
 * says otherwise; a page key of one character waits while this device has single keys off (read at each key, so the
 * account page's choice applies without a reload); a region key needs focus inside the element `region` returns. A
 * matched key's default is prevented. A focused radio lets no key through to the document, and a React Aria button takes
 * a chord for a press, so there a key is caught on its way in.
 * An earlier `preventDefault` does not stop a binding: a text field prevents Enter to stop the form submitting, and
 * ⌘Enter from that field must still save.
 */
export function useKeys(
  handlers: { [K in KeyId]?: (e: KeyboardEvent, chord: string) => void },
  { region, capture = false }: { region?: () => Element | null | undefined; capture?: boolean } = {},
) {
  const latest = useRef({ handlers, region });
  useLayoutEffect(() => { latest.current = { handlers, region }; });
  useEffect(() => {
    const listen = (e: KeyboardEvent) => {
      if (e.isComposing || e.key === "Process") return false;
      const { handlers: live, region: within } = latest.current;
      const inside = within?.();
      const hit = pick(e, Object.keys(live) as KeyId[], {
        // `data-page-keys`: the input a grid keeps ready, in which no entry begins with a page's key.
        typing: editable(e.target) && !(e.target as Element).hasAttribute("data-page-keys"),
        dialog: document.querySelector("[role=dialog], [role=alertdialog]") !== null,
        inRegion: !!inside && e.target instanceof Node && inside.contains(e.target),
        singleKeys: singleKeysOn(),
      });
      if (!hit) return false;
      e.preventDefault();
      live[hit.id]?.(e, hit.chord);
      return true;
    };
    const chordOn = (e: KeyboardEvent) => (e.ctrlKey || e.metaKey) && e.target instanceof Element && e.target.matches("button");
    const early = (e: KeyboardEvent) => capture || chordOn(e) || (e.target instanceof Element && e.target.matches('[type="radio"]'));
    const onWayIn = (e: KeyboardEvent) => { if (early(e) && listen(e) && !capture && chordOn(e)) e.stopPropagation(); };
    const onWayOut = (e: KeyboardEvent) => { if (!early(e)) listen(e); };
    document.addEventListener("keydown", onWayIn, true);
    document.addEventListener("keydown", onWayOut);
    return () => {
      document.removeEventListener("keydown", onWayIn, true);
      document.removeEventListener("keydown", onWayOut);
    };
  }, [capture]);
}
