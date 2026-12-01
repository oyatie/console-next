// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./widest.module.css";

/**
 * Text that holds the width of the widest value it can take (a count whose pages are still landing, at its total): as
 * the count grows it never moves what is drawn beside it. `align` is the side the text keeps to inside that width, and
 * `reserve` the class that sets the widest text in the value's own type. Its digits are drawn by CSS as zeros: in the
 * face that paints the value, and never page text that reads as a value.
 */
export function Widest({ children, widest, align = "start", reserve }: { children: ReactNode; widest: string; align?: "start" | "end"; reserve?: string }) {
  return <span className={s.widest} data-align={align}><span>{children}</span><span aria-hidden className={reserve}>{widest.split(/(\d)/).map((part, i) => i % 2 ? <i key={i} /> : part)}</span></span>;
}
