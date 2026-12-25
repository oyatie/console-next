// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./whole-dates.module.css";

const DATE = /(\d{4}-\d{2}-\d{2})/;

/** Running text whose dates stay whole at the end of a line: a browser may break one after its hyphens. */
export function WholeDates({ children }: { children: ReactNode }) {
  return typeof children === "string" && DATE.test(children)
    // One element, so that a parent that lays its children out keeps the sentence in one piece.
    ? <bdi>{children.split(DATE).map((part, i) => (i % 2 ? <time key={i} className={s.date}>{part}</time> : part))}</bdi>
    : children;
}
