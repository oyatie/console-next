// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./pane.module.css";

/** A plain pane beside a working one, parted from it by a rule on the side it meets (`edge`), without a side pane's own head, width handle or way to close. */
export function Pane({ edge, className, labelledBy, children }: { edge: "start" | "end"; className?: string; labelledBy?: string; children: ReactNode }) {
  const Root = labelledBy ? "section" : "div";
  return <Root className={`${s.pane}${className ? ` ${className}` : ""}`} data-edge={edge} aria-labelledby={labelledBy}>{children}</Root>;
}
