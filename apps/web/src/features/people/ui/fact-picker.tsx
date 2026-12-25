// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, type ComponentProps } from "react";
import { t } from "@console/i18n";
import { focusOnce } from "../../../lib/react/focus-once";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { LaterPicker } from "./use-fact-picker";

/**
 * The list a quick edit opens. The page does not wait for its code: it comes once the page is drawn
 * (`useFactPicker`), so the press on the edit mark draws the list at once, with the keyboard in it.
 */
export function FactPicker(props: ComponentProps<typeof LaterPicker>) {
  return (
    <Suspense fallback={<Skeleton bones={["line"]} label={t("common.loading")} />}>
      {/* The field that opened puts the keyboard in its first input; a list whose code came later takes it itself. */}
      <div ref={(el) => focusOnce(el?.querySelector("input") ?? null)}><LaterPicker {...props} /></div>
    </Suspense>
  );
}
