// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import s from "./widest.module.css";

/**
 * Text that holds the width of the widest value it can take (a count whose pages are still landing, at its total): as
 * the count grows it never moves what is drawn beside it. `align` is the side the text keeps to inside that width, and
 * `reserve` the class that sets the widest text in the value's own type. Its digits are drawn by CSS as zeros: in the
 * face that paints the value, and never page text that reads as a value.
 */
export function Widest({ children, widest, align = "start", reserve }: { children: ReactNode; widest: string; align?: "start" | "end"; reserve?: string }) {
  return <bdi className={s.widest} data-align={align}><bdi>{children}</bdi><bdi aria-hidden className={reserve}>{widest.split(/(\d)/).map((part, i) => i % 2 ? <i key={i} /> : part)}</bdi></bdi>;
}

/**
 * A count in words that keeps the room of the largest it has had: as it falls (99 after 100) neither its own first
 * character nor what is drawn beside it moves. Its type needs tabular digits. The room is that largest count itself, in
 * one run, not zeros: in any face the largest count fills it. `children` draws the words when they are more than text,
 * such as a link. Where a filter changes what is counted, key it on the filter: the room starts anew.
 */
export function HeldCount({ n, text, children = text }: { n: number; text: string; children?: ReactNode }) {
  const [most, setMost] = useState({ n, text });
  if (n > most.n) setMost({ n, text });
  return <bdi className={s.widest} data-align="start"><bdi>{children}</bdi><bdi aria-hidden data-room={most.text} /></bdi>;
}
