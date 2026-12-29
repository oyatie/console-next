// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

/** A missing workplace on either side is a plain transfer, as recorded by the server. */
export const moveKind = (from: string | null | undefined, to: string | null | undefined): "TRANSFER" | "relocate" =>
  from && to && from !== to ? "relocate" : "TRANSFER";

type Place = { name: string | null; address: string | null };
/**
 * The recorded place of work a transfer changes, before and after; null when nothing is typed or nothing would change. A
 * new place named without its address leaves none, as the server records it: the old place's would be wrong.
 */
export function worksiteChange(e: { worksite_name?: string | null; worksite?: string | null }, name: string, address: string): { from: Place; to: Place } | null {
  const from = { name: e.worksite_name ?? null, address: e.worksite ?? null };
  const to = { name: name.trim(), address: address.trim() || (name.trim() === from.name ? from.address : null) };
  return to.name && (to.name !== from.name || to.address !== from.address) ? { from, to } : null;
}

/** One side of a move in one line: the unit when it moves, and the place of work (its address when only that changes). */
export function joined(unit: string | false | undefined, place: ReturnType<typeof worksiteChange>, k: "from" | "to") {
  const what = place && place.from.name === place.to.name ? "address" : "name";
  return [unit, place && (place[k][what] ?? "—")].filter(Boolean).join(", ");
}

type Moved = Pick<components["schemas"]["EmployeeLifecycleEvent"], "event_type" | "from_org_unit" | "to_org_unit" | "to_workplace_id" | "from_worksite_name" | "to_worksite_name" | "from_worksite_address" | "to_worksite_address">;
/** A transfer that moves the person to another workplace of their legal entity is a relocation, told as one. */
export const relocates = (x: Pick<Moved, "event_type" | "to_workplace_id">) => x.event_type === "TRANSFER" && Boolean(x.to_workplace_id);
/**
 * What a recorded act moved someone from and to: the unit, the recorded place of work (its address when only that
 * changed), or both, named in one line. `unit` is false when the place of work alone changed.
 */
export function sides(x: Moved): { unit: boolean; place: "name" | "address" | null; from: string; to: string } {
  const place = !x.to_worksite_name ? null : x.to_worksite_name !== x.from_worksite_name ? "name" : x.to_worksite_address !== x.from_worksite_address ? "address" : null;
  const unit = place === null || relocates(x) || x.to_org_unit !== x.from_org_unit;
  const side = (k: "from" | "to") => [unit && x[`${k}_org_unit`], place && (x[`${k}_worksite_${place}`] ?? "—")].filter(Boolean).join(", ");
  return { unit, place, from: side("from"), to: side("to") };
}
