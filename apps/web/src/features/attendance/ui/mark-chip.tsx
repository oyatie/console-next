import { ATTENDANCE_MARK, labeled } from "../../../lib/labels";
import { Chip } from "../../../ui/chip";
import type { Mark } from "../api";
import { GLYPH, markTone } from "../domain/day";

/** A person-day mark as a glyph and its word (▲ blocks the close, ◆ needs a decision, ● for reference); never colour only. */
export function MarkChip({ mark, declared }: { mark: Mark; declared?: boolean }) {
  const { label } = labeled(ATTENDANCE_MARK, mark);
  const tone = markTone(mark, declared);
  return <Chip tone={tone}><span aria-hidden>{tone && GLYPH[tone]}</span> {label}</Chip>;
}

/** Dense cells keep the status word visible alongside its redundant glyph. */
export function MarkGlyph({ mark, declared }: { mark: Mark; declared?: boolean }) {
  const { label } = labeled(ATTENDANCE_MARK, mark);
  const tone = markTone(mark, declared);
  return <span title={label}><span aria-hidden>{tone && GLYPH[tone]}</span><span>{label}</span></span>;
}
