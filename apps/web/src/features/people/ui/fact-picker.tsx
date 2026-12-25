// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, type ComponentProps } from "react";
import { t } from "@console/i18n";
import { unfocused } from "../../../lib/react/announce";
import { focusOnce } from "../../../lib/react/focus-once";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { LaterPicker } from "./use-fact-picker";

/**
 * The list a quick edit opens. The page does not wait for its code: it comes once the page is drawn
 * (`useFactPicker`), so the press on the edit mark draws the list at once, with the keyboard in it.
 */
export function FactPicker(props: ComponentProps<typeof LaterPicker>) {
  return (
    // The placeholder holds the keyboard, so Escape and going on to another field close the edit before its code came.
    <Suspense fallback={<div tabIndex={-1} ref={focusOnce}><Skeleton bones={["line"]} label={t("common.loading")} /></div>}>
      {/* A list whose code came later takes the keyboard itself, unless it went on meanwhile: then neither now nor at a later draw. */}
      <div ref={(el) => {
        const input = el?.querySelector("input") ?? null;
        if (input && !unfocused()) input.dataset.focused = "1";
        focusOnce(input);
      }}><LaterPicker {...props} /></div>
    </Suspense>
  );
}
