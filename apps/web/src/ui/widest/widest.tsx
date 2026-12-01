// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./widest.module.css";

/**
 * Text that holds the width of the widest value it can take (a count whose pages are still landing, at its total): as
 * the count grows it never moves what is drawn beside it. `align` is the side the text keeps to inside that width. The
 * widest text's digits are drawn as figure spaces, one tabular digit wide, so the reserve never reads as a value.
 */
export function Widest({ children, widest, align = "start" }: { children: ReactNode; widest: string; align?: "start" | "end" }) {
  return <span className={s.widest} data-align={align}><span>{children}</span><span aria-hidden>{widest.replace(/\d/g, "\u2007")}</span></span>;
}
