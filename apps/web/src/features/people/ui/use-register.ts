import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { localChunk } from "../../../lib/chunk-guard";
import { useCommand } from "../../../lib/react/command";
import { failureText } from "../../../lib/refusal";
import { phoneE164, FORMATS } from "../../../lib/pure/formats";
import { birthDate, contractEnd, numberKind, type Draft } from "../domain/register";
import { createEmployee, problemOf, setupDeleteEmployee, signedIn } from "../api";
import type { resolvePlace } from "../domain/register-place";
import type { RunRow } from "./register-run-table";
import { wholeOf } from "../../../ui/number-field/whole-amount";

type Detail = components["schemas"]["EmployeeDetail"];
export type RegisterInput = { next: boolean; override?: components["schemas"]["DuplicateOverride"] };

/** Reads a registration changes: the roster, units' headcount, the next employee number, entities' and workplaces' counts (their end options too) and the setup checklist. */
export const REGISTER_READS = ["/api/v1/employees", "/api/v1/employee-number-rules", "/api/v1/org-units", "/api/v1/legal-entities", "/api/v1/org-structure", "/api/v1/onboarding", "/api/v1/workplaces", "/api/v1/me/action-inbox", "/api/v1/statutory"] as const;

type Kind = NonNullable<ReturnType<typeof numberKind>>;
type Registration = { out: Detail; missed?: { kind: Kind; error: unknown } };
/**
 * The registration number's digits, held outside the draft and the command's input. `taken` clears the field once the
 * person exists; `halted` keeps the refusal after which no later number in this run can be recorded.
 */
export type NumberHolder = { digits: { current: string }; halted: { current: unknown }; taken?: () => void };
// After the hourly limit, or in a browser without passkeys, every further passkey prompt would fail the same way.
const halts = (error: unknown) => problemOf(error)?.code === "rrn_record_rate_limited" || (error instanceof Error && error.message === "passkey_unavailable");

/**
 * Creates the person, then records the registration number typed with them: the record's passkey is bound to the new
 * id, so it can only follow the create. The digits are taken only once the person exists (a refused create keeps them
 * for the next try), and whatever the record answers, the registration stands: a number not recorded comes back in
 * `missed`, never as the command's failure, which would send the person again.
 */
export async function registerThenRecord(
  number: NumberHolder,
  create: (idType: Kind | undefined) => Promise<Detail>,
  record: (id: string, digits: string) => Promise<unknown>,
): Promise<Registration> {
  let digits = number.digits.current;
  const kind = numberKind(digits);
  const out = await create(kind ?? undefined);
  number.digits.current = "";
  number.taken?.();
  if (!kind) return { out };
  try {
    if (number.halted.current !== undefined) return { out, missed: { kind, error: number.halted.current } };
    await record(out.employee.id, digits);
    return { out };
  } catch (error) {
    if (halts(error)) number.halted.current = error;
    return { out, missed: { kind, error } };
  } finally {
    digits = "";
  }
}

/**
 * shortcut: a server of the release before refuses a namesake's bare answer unread, for its missing reason; the one it
 * takes is sent then, under a key of its own (the first names the refused request). Call createEmployee again, and drop
 * this, once every server runs the release that takes the bare answer.
 */
const createOnEitherServer = (body: Parameters<typeof createEmployee>[0], by = signedIn()) => createEmployee(body).catch((error: unknown) => {
  // Settled: the check after a lost answer starts again at the first key, whose request was refused.
  const refusal = problemOf(error);
  if (!body.duplicate_override || !refusal || !["validation", "command_settled"].includes(refusal.code) || refusal.errors.length > 0 || by !== signedIn()) throw error;
  return createEmployee({ ...body, idempotency_key: `${body.idempotency_key}-reason`, duplicate_override: { ...body.duplicate_override, reason_code: "OTHER", note: t("register.dup.otherLabel") } });
});

/**
 * One registration in one call (MR-22): the person, their company · workplace from the chosen place, and the BW-19 exception
 * when the user said a candidate is someone else. Company and site texts are display snapshots of that place. `number`
 * holds the registration number's digits outside the draft and the command's input, as the card's own entry does.
 */
export function useRegister(d: Draft, place: ReturnType<typeof resolvePlace>, number: NumberHolder, onSuccess: (out: Registration, input: RegisterInput) => void) {
  return useCommand({
    run: async ({ override }: RegisterInput, key: string) => {
      const by = signedIn();
      return { by, ...await registerThenRecord(number, (id_type) => createOnEitherServer({
            name: d.name.trim(),
            employee_number: d.numberMode === "manual" ? d.number.trim() : undefined,
            company: place?.entity || undefined,
            site: place?.site || undefined,
            org_unit_id: d.unitId || undefined,
            legal_entity_id: place?.entityId ?? undefined,
            workplace_id: place?.workplaceId ?? undefined,
            // A place without a branch is a gap the sheet names before sending (gaps "workplace").
            home_branch_id: place?.branchId ?? undefined,
            employment_type: d.type ?? undefined,
            // The server keeps E.164; an incomplete number goes as typed and comes back as a field error.
            phone: d.phone.trim() ? (phoneE164(d.phone) ?? FORMATS.phone.display(d.phone)) : undefined,
            position: d.position.trim() || undefined,
            base_pay_won: wholeOf(d.pay) ?? undefined,
            pay_unit: d.pay ? "MONTHLY" : undefined,
            hire_date: d.hire,
            contract_end_date: contractEnd(d) || undefined,
            work_email: d.workEmail.trim() || undefined,
            birth_date: birthDate(d) || undefined,
            id_type,
            duplicate_override: override,
            idempotency_key: key,
      // The record's code loads only when a number was typed. Wrapped so the record's own refusal is not taken for a
      // failed chunk (which reloads the page), and a chunk that is gone comes back as a number not recorded.
      // Someone else signed in since: the number is not sent as theirs.
      }), async (id, digits) => by === signedIn() && localChunk(import("../api/record")).then((m) => m.recordRrn(id, digits))) };
    },
    invalidates: REGISTER_READS,
    // Someone else signed in meanwhile: whom this account registered is not theirs to see.
    onSuccess: ({ by, ...out }, input) => { if (by === signedIn()) onSuccess(out, input); },
  });
}

type Undo = { id: string; updatedAt: string };
type Tell = (id: string, undo: RunRow["undo"], why?: RunRow["why"]) => void;
/** The setup delete says a bare conflict only of a record changed since it was read. */
const changedSince = (error: unknown) => problemOf(error)?.code === "conflict";
const undoOne = async ({ id, updatedAt }: Undo) => {
  try {
    // a fixed internal code; the setup delete takes any code, and no reason list exists for it yet.
    await setupDeleteEmployee(id, { expected_updated_at: updatedAt, reason_code: "REGISTRATION_UNDO", register_kept: true });
  } catch (error) {
    // Gone already, by an undo whose answer was lost or by someone else.
    if (problemOf(error)?.code !== "not_found") throw error;
  }
};

/** Undo of a registration in the setup phase (MR-26 setup delete): the record and its employee number go. */
export const useUndoRegister = (tell: Tell) => useCommand({
  run: (p: Undo) => undoOne(p).catch((error: unknown) => {
    if (changedSince(error)) tell(p.id, "changed", { code: "conflict" });
    throw error;
  }),
  invalidates: REGISTER_READS,
  onSuccess: (_, { id }) => tell(id, "done"),
});

/**
 * Undo of one or several, one after another, `tell` called as each goes and with what became of it; the lists are read
 * again once, after the last. The first person a server that is not there leaves without an answer ends it (the next
 * would wait as long), and so does another account signing in: the rest are not theirs to undo.
 * Not the bulk setup delete: that one checks no version, so it would delete what someone else changed since.
 */
export const useUndoAll = (tell: Tell) => useCommand({
  run: async (people: readonly Undo[]) => {
    const by = signedIn();
    for (const p of people) tell(p.id, "sent");
    let silent = false;
    for (const p of people) {
      if (silent || by !== signedIn()) tell(p.id, "refused", { code: "not_tried" });
      else await undoOne(p).then(() => tell(p.id, "done"), (error) => {
        const answer = problemOf(error);
        silent = !answer?.status || [502, 503, 504].includes(answer.status);
        tell(p.id, changedSince(error) ? "changed" : "refused", !answer?.status ? { code: "no_answer" } : { code: answer?.code, message: failureText(error) });
      });
    }
  },
  invalidates: REGISTER_READS,
});
