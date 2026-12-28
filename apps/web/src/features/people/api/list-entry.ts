// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import type { components } from "@console/api/schema";
import { correctEmployee, isStale, type CorrectionChanges } from "../api";
import { versionPast } from "./changed-since";
import { personalFactsQuery, registerFactsQuery, type PersonalFacts, type RegisterFacts } from "./record";

type Contact = components["schemas"]["EmergencyContact"];
type Career = components["schemas"]["EmployeeCareer"];
/** One entry of a list the server keeps whole: added (`now` alone), or `was`, as it read at `at`, changed into `now`. */
type EntryEdit<T> = { now: T; was?: undefined; at?: undefined } | { now: T; was: T; at: string };

/** The list with the edit in it; undefined once the entry it changes is no longer there as it was. */
function withEntry<T>(list: readonly T[], edit: EntryEdit<T>): T[] | undefined {
  if (edit.was === undefined) return [...list, edit.now];
  const same = JSON.stringify(edit.was);
  const at = list.findIndex((x) => JSON.stringify(x) === same);
  return at < 0 ? undefined : list.map((x, i) => (i === at ? edit.now : x));
}

/** A list that somebody changes again at every try: the last refusal is shown then. */
const MAX_TRIES = 3;

/**
 * Writes one entry into a list that is stored whole: into the list as it is now, so an entry a colleague added or changed
 * meanwhile stays. Only the very entry being changed can be lost to them, and that is refused, naming who changed it.
 */
async function correctEntry<R extends { updated_at: string }, T>(id: string, field: string, shown: R | undefined, reread: () => Promise<R>, list: (read: R) => T[], edit: EntryEdit<T>, reason?: string) {
  for (let read = shown ?? (await reread()), tries = 1; ; tries++) {
    const next = withEntry(list(read), edit);
    if (!next) {
      const gone = new ApiError(409, "stale_revision", "", [], undefined, false);
      if (edit.at !== undefined) await versionPast(id, edit.at, "", [field], gone);
      throw gone;
    }
    try {
      return await correctEmployee(id, read.updated_at, { [field]: next } as CorrectionChanges, reason);
    } catch (e) {
      if (!isStale(e) || tries === MAX_TRIES) throw e;
      read = await reread().catch((): never => { throw e; });
    }
  }
}
/** A contact as the server takes it: what a read adds to it (who recorded it, on which basis) stays behind. */
export const contactInput = ({ name, relation, phone, contact_notified }: Contact): Contact => ({ name, relation, phone, contact_notified: contact_notified ?? false });

export const correctContact = (id: string, shown: PersonalFacts | undefined, edit: EntryEdit<Contact>, reason?: string) =>
  correctEntry(id, "emergency_contacts", shown, () => personalFactsQuery(id).queryFn(), (read) => (read.emergency_contacts ?? []).map(contactInput), edit, reason);
export const correctCareer = (id: string, shown: RegisterFacts | undefined, edit: EntryEdit<Career>, reason?: string) =>
  correctEntry(id, "careers", shown, () => registerFactsQuery(id).queryFn(), (read) => read.careers ?? [], edit, reason);
