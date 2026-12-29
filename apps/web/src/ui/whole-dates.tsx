// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./whole-dates.module.css";

const HYPHENED = /(\d+(?:-\d+)+)/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;

/** Running text whose dates and numbers (a phone, a registration) stay whole at the end of a line: a browser may break one after its hyphens. */
export function WholeDates({ children }: { children: ReactNode }) {
  return typeof children === "string" && HYPHENED.test(children)
    // One element, so that a parent that lays its children out keeps the sentence in one piece.
    ? <bdi>{children.split(HYPHENED).map((part, i) => { const Part = DATE.test(part) ? "time" : "span"; return i % 2 ? <Part key={i} className={s.date}>{part}</Part> : part; })}</bdi>
    : children;
}
