// SPDX-License-Identifier: LicenseRef-Proprietary
// What is planned for a record: the days ahead on which it changes, what stands from each, and the change that plans a
// day again after it was taken back. Pure.
import type { LegalEntity, Workplace } from "@console/api/pending";
import { REASON } from "./revise";
import { entityInput, registrationInput, workplaceInput } from "./view";

type Dated = { version: number; effective_from: string; status?: string };
/** `open`: the day can be taken back. The last one goes first, and a day that closes the record belongs to its closing. */
export type PlannedDay<S> = { from: string; state: S; before: S; open: boolean };

export function plannedDays<S extends Dated>(r: { current?: S | null; scheduled?: readonly S[] }): PlannedDay<S>[] {
  const now = r.current;
  if (!now) return [];
  const byDay = new Map<string, S>();
  // A record that starts ahead gives its first state as the one that stands and as a planned one.
  const ahead = (r.scheduled ?? []).filter((x) => x.effective_from > now.effective_from);
  for (const x of ahead.toSorted((a, b) => a.effective_from.localeCompare(b.effective_from) || a.version - b.version)) byDay.set(x.effective_from, x);
  const states = [now, ...byDay.values()];
  return states.slice(1).map((state, i) => ({ from: state.effective_from, state, before: states[i]!, open: i === byDay.size - 1 && state.status !== "CLOSED" }));
}

const again = (from: string, expected_version: number) => ({ effective_from: from, reason_code: REASON.rev, expected_version });
export type EntityState = NonNullable<LegalEntity["current"]>;
export type RegistrationState = NonNullable<LegalEntity["registrations"][number]["current"]>;
export type WorkplaceState = NonNullable<Workplace["current"]>;

/** The planned state sent again; null for a reader who may not see the representatives, since it would erase them. */
export function plannedEntity(e: LegalEntity, d: PlannedDay<EntityState>, version: number) {
  const base = entityInput(e, d.state);
  return base && { ...base, directors: d.state.directors?.map(({ role, name, appointed_on }) => ({ role, name, appointed_on })), ...again(d.from, version) };
}
export function plannedRegistration(e: LegalEntity, id: string, d: PlannedDay<RegistrationState>, version: number) {
  const { status, status_since = null, status_until = null } = d.state;
  const base = registrationInput(e, id, d.state);
  return base && { ...base, status, status_since, status_until, ...again(d.from, version) };
}
export function plannedWorkplace(e: LegalEntity, w: Workplace, d: PlannedDay<WorkplaceState>, version: number) {
  const base = workplaceInput(e, { ...w, current: d.state });
  return base && { ...base, ...again(d.from, version) };
}
