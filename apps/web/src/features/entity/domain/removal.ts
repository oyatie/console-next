// SPDX-License-Identifier: LicenseRef-Proprietary
/** The setup-removal read: who removing the place touches. */
type People = { people: number; former_in_register: number };

/** How the people of a workplace or legal entity removed during setup go: moved to `to`, or their registrations cancelled. */
export type Removal = { way: "move" | "cancel" | null; to: string | null; kept: boolean };
export const NO_REMOVAL: Removal = { way: null, to: null, kept: false };

/** Whether the removal can go: nobody is there, or the people's way is complete (a workplace to move to, or the register kept). */
export function removalReady(r: Removal, people: People | undefined) {
  if (!people) return false;
  if (people.people === 0) return true;
  return r.way === "move" ? r.to !== null : r.way === "cancel" && (people.former_in_register === 0 || r.kept);
}

/** What the removal sends about its people: the count the dialog showed and their way. */
export function removalBody(r: Removal, people: People) {
  return r.way === "move" ? { people: people.people, move_to_workplace_id: r.to ?? undefined } : { people: people.people, cancel_registrations: true, register_kept: r.kept };
}

/** Deleted rather than closed: never used, or, in setup, held only by the people placed there now (they go with it). */
export const deletes = (end: { phase: string; delete: { allowed: boolean; refusal?: string } }) =>
  end.delete.allowed || (end.phase === "SETUP" && end.delete.refusal === "record_in_use");
