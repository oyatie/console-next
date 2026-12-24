// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { mountDock } from "./dock";

/**
 * All floating status shares one stack, outside the page's layout and scrolling region. What stands here belongs to the
 * page (its path and tab) it was shown on and leaves with it, in the frame of the press: a commit bar the next page
 * brings later, on a slow line, then moves nothing. Only what has no answer yet stays, and a notice about the record
 * while the reader changes that record's tabs.
 */
export function StatusDock({ children }: { children: ReactNode }) {
  const [target] = useState(() => typeof document === "undefined" ? null : document.createElement("div"));
  useLayoutEffect(() => target ? mountDock(target) : undefined, [target]);
  return target ? createPortal(children, target) : children;
}
