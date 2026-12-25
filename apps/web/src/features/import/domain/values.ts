// Value links (spec E7-values): the dry run's value questions grouped by what they map (unit, workplace, type, status,
// leave type), one row per text in the file, the tenant's remembered answers among them. Pure.
import { FORMATS } from "../../../lib/pure/formats";
import { IMPORT_STATUSES, LEAVE_TYPES, type ImportDryRun, type ImportRow, type ReviewItem } from "./contract";

export const VALUE_DECISIONS = ["company_map", "unit_map", "workplace_map", "employment_type_map", "status_map", "leave_type_map", "exit_map"] as const;
export type ValueDecision = (typeof VALUE_DECISIONS)[number];

/** An item the value-link table answers (a text mapped to a place or a code), not the queue. */
export const isValueItem = (i: ReviewItem) => (VALUE_DECISIONS as readonly string[]).includes(i.resolution?.decision ?? "");

/** A legal entity answer's key ("<length>:<company>:<registration digits>") as the file named it. */
const companyText = (key: string) => {
  const rest = key.slice(key.indexOf(":") + 1);
  const cut = rest.lastIndexOf(":");
  const number = rest.slice(cut + 1);
  return [rest.slice(0, cut), number && FORMATS.bizRegNo.display(number)].filter(Boolean).join(" · ");
};

/** A remembered answer as an item of its own, so it opens and is answered like any other (never blocking). */
const fromMemory = (decision: ValueDecision, key: string): ReviewItem => ({
  id: `remembered:${decision}:${key}`,
  reason: "remembered",
  blocking: false,
  sheet: "",
  rows: 0,
  value: decision === "company_map" ? companyText(key) : key,
  resolution: { decision, key, choices: decision === "status_map" ? [...IMPORT_STATUSES] : decision === "leave_type_map" ? [...LEAVE_TYPES] : [] },
});

/** One text of the file: its item (served, or from the tenant's memory) and whether memory answered it, or the catalog. */
export type ValueRow = { item: ReviewItem; remembered: boolean; auto?: string };
export type ValueGroup = { decision: ValueDecision; rows: ValueRow[]; open: number };

/** The groups in a fixed order, each with its served questions first (blocking first, as served) and then memory's. */
export function valueGroups(dry: ImportDryRun): ValueGroup[] {
  const served = dry.review.items.filter(isValueItem);
  return VALUE_DECISIONS.map((decision) => {
    // Items that share an answer key are one question: one answer covers all their rows (the first served stands for them).
    const byKey = new Map<string, ReviewItem>();
    for (const i of served) {
      if (i.resolution!.decision !== decision) continue;
      const seen = byKey.get(i.resolution!.key);
      byKey.set(i.resolution!.key, seen ? { ...seen, rows: seen.rows + i.rows, blocking: seen.blocking || i.blocking } : i);
    }
    const asked = [...byKey.values()];
    const keys = new Set(asked.map((i) => i.resolution!.key));
    const kept = dry.remembered.filter((r) => r.decision === decision);
    const memory = kept.filter((r) => !keys.has(r.key)).map((r) => fromMemory(decision, r.key));
    // Labels the catalog mapped without asking (BE-MIG W02): listed, never silent, and overridable like any answer.
    const auto = decision === "employment_type_map" ? (dry.auto_mapped ?? []).filter((a) => !keys.has(a.value) && !memory.some((m) => m.value === a.value)) : [];
    return {
      decision,
      rows: [
        // An exit date's item stays once answered, by memory too, to change the answer for all its people or for one.
        ...asked.map((item) => ({ item, remembered: decision === "exit_map" && kept.some((r) => r.key === item.resolution!.key) })),
        ...memory.map((item) => ({ item, remembered: true })),
        ...auto.map((a) => ({ item: { ...fromMemory(decision, a.value), id: `auto:${a.value}`, reason: "auto_mapped", rows: a.rows }, remembered: false, auto: a.code })),
      ],
      // A department offered for creation is answered by the offer, not left to choose.
      open: asked.filter((i) => i.reason !== "unit_to_create" && i.reason !== "exit_answered").length,
    };
  }).filter((g) => g.rows.length > 0);
}

/** Whether the row's department is offered for creation at its workplace: it is placed there once created. */
export const unitToCreate = (dry: ImportDryRun, r: ImportRow) =>
  !!r.unit_name && dry.review.items.some((i) => i.reason === "unit_to_create" && i.value === r.unit_name && i.workplace_id === r.new_person?.workplace_id);

/** The value row's item by its id, a served question's or one memory or the catalog answered, so each opens and is answered alike. */
export const valueItem = (dry: ImportDryRun, id: string | null) =>
  id === null ? undefined : valueGroups(dry).flatMap((g) => g.rows).find((r) => r.item.id === id)?.item;
