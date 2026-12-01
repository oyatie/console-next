// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./widest.module.css";

/**
 * Text that holds the width of the widest value it can take (a count whose pages are still landing, at its total): as
 * the count grows it never moves what is drawn beside it. The text keeps to the start of that width, so it grows away
 * from where it starts: kept to the end, it would move its start as it grew, which the browser counts as a layout
 * shift. `reserve` is the class that sets the widest text in the value's own type. Its digits are drawn by CSS as
 * zeros: in the face that paints the value, and never page text that reads as a value.
 */
export function Widest({ children, widest, reserve }: { children: ReactNode; widest: string; reserve?: string }) {
  return <bdi className={s.widest}><bdi>{children}</bdi><bdi aria-hidden className={reserve}>{widest.split(/(\d)/).map((part, i) => i % 2 ? <i key={i} /> : part)}</bdi></bdi>;
}
