// SPDX-License-Identifier: LicenseRef-Proprietary
import { fmtNumber } from "@console/i18n/format";
import s from "./badge.module.css";

type BadgeTone = "neutral" | "attention" | "inverse";

/**
 * A compact count pill beside a navigation item, tab, or primary command. Renders `<data>` so importing
 * `Badge` never increments a screen's standing-text block count.
 */
export function Badge({
  count,
  more = false,
  max = Infinity,
  tone = "neutral",
}: {
  /** Numeric count formatted with locale separators. */
  count: number;
  /** The count is a lower bound (the server stopped counting), so it reads with a plus. */
  more?: boolean;
  /** A larger count reads as this number and a plus, where the badge has a fixed room. */
  max?: number;
  /** `attention` for actionable frame counts, `inverse` inside a primary button, `neutral` elsewhere. */
  tone?: BadgeTone;
}) {
  return (
    <data value={String(count)} data-count="" className={s.badge} data-tone={tone}>
      {more || count > max ? `${fmtNumber(Math.min(count, max))}+` : fmtNumber(count)}
    </data>
  );
}
