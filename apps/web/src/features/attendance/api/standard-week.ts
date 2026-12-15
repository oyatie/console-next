// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { assignSchedule, createPattern, type Pattern, type PatternInput } from "../api";
import { emptyWeek } from "../domain/pattern";

// One assignment names at most this many targets.
const TARGETS = 20;

/** Monday to Friday 09:00–18:00 with a 12:00–13:00 break; Saturday a day off, Sunday the weekly holiday. */
const standardWeek = (name: string): PatternInput => ({
  name,
  kind: "WEEKLY",
  days: emptyWeek().map(d => d.kind === "WORK" ? { kind: "WORK", shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }] } } : d),
});

/**
 * Adds the standard week, or reuses the one added before, and gives it to every legal entity from the month's first day.
 * Each write's key derives from the one intent, so a retry replays the writes already made instead of repeating them.
 */
export async function applyStandardSchedule({ patterns, entities, month, key }: {
  patterns: Pick<Pattern, "id" | "name" | "status">[];
  entities: string[];
  month: string;
  key: string;
}) {
  const name = t("attendance.firstRun.standard.name");
  // Active pattern names are unique regardless of case and surrounding space.
  const same = (p: Pick<Pattern, "name" | "status">) => p.status === "ACTIVE" && p.name.trim().toLowerCase() === name.toLowerCase();
  const pattern = patterns.find(same) ?? await createPattern(standardWeek(name), `${key}-pattern`);
  for (let i = 0; i < entities.length; i += TARGETS) {
    await assignSchedule({
      targets: entities.slice(i, i + TARGETS).map(scope_id => ({ scope_kind: "LEGAL_ENTITY" as const, scope_id })),
      pattern_id: pattern.id,
      effective_from: `${month}-01`,
      reason: "STANDARD",
    }, `${key}-assign-${i}`);
  }
}
