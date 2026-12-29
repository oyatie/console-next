// A plan → the two setup batches the server takes (MR-29 entity-setup for new workplace, MR-12 org-structure for department).
// Pure. New workplace are written first; their ids come back on the entity receipt (by ref) and place the department.
import type { EntitySetupOp, InsurerInput, OrgSetupOp, WithholdingMode } from "@console/api/pending";
import { krAddress, lacksDistrict, type AddrDraft } from "../../../reference/entity/domain/address";
import { activeChanges, type PlanRoot, type PlanRow } from "./plan";

/** The statutory questions a new workplace answers, with no default (S7 paste, R10, R12). */
export type SiteAnswers = {
  /** HEAD: filed with the head office (a corporation's default); OWN: the workplace files its own (independent accounts, Income Tax Act §7①4). */
  withholding: "HEAD" | "OWN" | null;
  /** LATER: established, numbers to come; MAIN: one unit with the main workplace's numbers; NONE: not yet. */
  insurance: "LATER" | "MAIN" | "NONE" | null;
  /** MAIN: the same-legal entity workplace whose numbers it shares. */
  mainWorkplaceId: string | null;
  /** The server still requires these two for a workplace without a registration certificate (contract gap: S7 draws them as to-dos). */
  address: AddrDraft | null;
  openedOn: string;
};
export const emptyAnswers = (): SiteAnswers => ({ withholding: null, insurance: null, mainWorkplaceId: null, address: null, openedOn: "" });
// A typed address that names no district is not an answer: the server refuses it.
const placed = (a: SiteAnswers) => a.address !== null && !lacksDistrict(a.address);
export const answered = (a: SiteAnswers) =>
  a.withholding !== null && a.insurance !== null && (a.insurance !== "MAIN" || a.mainWorkplaceId !== null) && placed(a) && a.openedOn !== "";
/**
 * How many of the questions still hold the save (the card's "n to choose"). In setup none has to be answered; an answer
 * begun does hold it: a typed address the server refuses, or shared insurance numbers with no main workplace chosen.
 */
export const openQuestions = (a: SiteAnswers, setup = false) =>
  setup ? Number(a.address !== null && !placed(a)) + Number(a.insurance === "MAIN" && a.mainWorkplaceId === null) : [a.withholding !== null, a.insurance !== null && (a.insurance !== "MAIN" || a.mainWorkplaceId !== null), placed(a), a.openedOn !== ""].filter((x) => !x).length;

const INSURERS = ["NPS", "NHIS", "EI", "IACI"] as const;
// PART_OF goes as ESTABLISHED_NUMBER_PENDING (an ESTABLISHED row needs its own management number, which a unit that
// shares the main workplace's numbers does not have); revisit when the server takes PART_OF without a status.
const insurance = (a: SiteAnswers): { shortcut: "ALL_ESTABLISHED_NUMBERS_LATER" | "NONE_YET" | "PER_INSURER"; insurers: InsurerInput[] } =>
  a.insurance === "MAIN"
    ? { shortcut: "PER_INSURER", insurers: INSURERS.map((insurer) => ({ insurer, status: "ESTABLISHED_NUMBER_PENDING", unit_mode: "PART_OF", main_workplace_id: a.mainWorkplaceId })) }
    : { shortcut: a.insurance === "LATER" ? "ALL_ESTABLISHED_NUMBERS_LATER" : "NONE_YET", insurers: [] };

/** A new workplace's ref, which also keys its answers; `prefix` keeps several legal entities' plans apart in one batch. */
export const wpRef = (at: number, prefix = "") => `${prefix}wp${at}`;
const unitRef = (at: number, prefix: string) => `${prefix}u${at}`;

/**
 * The new workplace as CREATE_WORKPLACE ops (empty when the root is a workplace or nothing new). `corp`: a corporation files
 * at its head office by statute, so only the exception is sent. `setup`: a new workplace goes with what was answered; the
 * server keeps it as a draft, and the rest is completed on its record.
 */
export function entityOps(root: PlanRoot, rows: PlanRow[], answers: Record<string, SiteAnswers>, corp: boolean, prefix = "", setup = false): EntitySetupOp[] {
  if (root.kind !== "entity") return [];
  return rows
    .filter((r) => r.level === "workplace" && r.status === "create")
    .map((r) => {
      const a = answers[wpRef(r.at, prefix)] ?? emptyAnswers();
      if (!setup && !answered(a)) throw new Error("unanswered workplace");
      const withholding: WithholdingMode | null = a.withholding === "OWN" ? "OWN_INDEPENDENT_ACCOUNTS" : corp || a.withholding === null ? null : "HEAD_OFFICE";
      return {
        op: "CREATE_WORKPLACE",
        ref: wpRef(r.at, prefix),
        legal_entity_id: root.node.id,
        workplace: {
          name: r.name,
          ...(a.address ? { same_address_as_registration: false, address: krAddress(a.address) } : {}),
          ...(a.openedOn ? { opened_on: a.openedOn } : {}),
          ...(a.withholding ? { withholding_mode: withholding } : {}),
          ...(a.insurance ? { insurance: insurance(a) } : {}),
        },
      };
    });
}

/** The rows a department batch writes, in its order: the new departments and those given another head or code. */
export const deptWrites = (rows: PlanRow[]) => rows.filter((r) => r.level === "dept" && (r.status === "create" || (r.status === "link" && activeChanges(r).length > 0)));

/**
 * The department writes, in row order so a parent comes before its children: a new one with its code and head, and a
 * standing one's details where its row changes them. `workplaceIds` maps a new workplace's ref (wp<at>) to the id the
 * entity receipt returned.
 */
export function orgOps(root: PlanRoot, rows: PlanRow[], workplaceIds: Record<string, string>, prefix = ""): OrgSetupOp[] {
  const byAt = new Map(rows.map((r) => [r.at, r]));
  return deptWrites(rows).map((r) => {
    const [head, code] = (["head", "code"] as const).map((field) => activeChanges(r).find((c) => c.field === field)?.to.id);
    // Both are sent as the full new values, so the one the row does not change goes as it stands.
    if (r.existing)
      return { op: "SET_DETAILS", org_unit_id: r.existing.id, expected_version: r.existing.version!, code: code ?? r.existing.code ?? null, head_employee_id: head ?? r.existing.head?.employee_id ?? null };
    const p = r.parent === undefined ? undefined : byAt.get(r.parent);
    const place: Partial<OrgSetupOp> =
      !p ? { workplace_id: root.node.id }
      : p.status === "create" && p.level === "workplace" ? { workplace_id: workplaceIds[wpRef(p.at, prefix)] }
      : p.status === "create" ? { parent_ref: unitRef(p.at, prefix) }
      : p.level === "workplace" ? { workplace_id: p.existing!.id }
      : { parent_org_unit_id: p.existing!.id };
    return { op: "CREATE", ref: unitRef(r.at, prefix), name: r.name, ...place, ...(code ? { code } : {}), ...(head ? { head_employee_id: head } : {}) };
  });
}

/** Each workplace's head and code: the batches take neither, so they are written by themselves once the workplace stands. */
export const siteWrites = (rows: PlanRow[], workplaceIds: Record<string, string>, prefix = "") =>
  rows
    .filter((r) => r.level === "workplace")
    .flatMap((r) => activeChanges(r).map((c) => ({ id: r.existing?.id ?? workplaceIds[wpRef(r.at, prefix)]!, name: r.name, field: c.field, from: c.from?.id ?? null, to: c.to.id })));

/** Whether the plan can be committed: nothing left to fix and no question of a new workplace that holds it. */
export const ready = (rows: PlanRow[], answers: Record<string, SiteAnswers>, prefix = "", setup = false) =>
  rows.length > 0 &&
  rows.every((r) => r.status === "link" || r.status === "create") &&
  rows.some((r) => r.status === "create" || activeChanges(r).length > 0) &&
  rows.filter((r) => r.level === "workplace" && r.status === "create").every((r) => !openQuestions(answers[wpRef(r.at, prefix)] ?? emptyAnswers(), setup));
