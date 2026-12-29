// How people's lifecycle events and exit steps read: codes to message ids and words.
import { ApiError } from "@console/api";
import type { components } from "@console/api/schema";
import { isMessageId, t, type MessageId } from "@console/i18n";
import { fmtDate, fmtDateTime, fmtKrw, fmtMinutes, fmtMonth, fmtNumber } from "@console/i18n/format";
import type { IneligibleSeverance } from "./domain/severance";
import type { Contract } from "./domain/facts";
import { CHANGE_REQUEST_STATUS, EMPLOYMENT_TYPE, INSURER, LEAVE_TYPE, LIFECYCLE_EVENT, LIFECYCLE_STATE, PAY_UNIT, actor, codeText, label, labeled, type Labeled } from "../../lib/labels";
import { phoneDisplay } from "../../lib/pure/formats";
import type { ChangeRequest, LifecycleEvent } from "./api";
import { foundChange } from "./api/stale-fields";
import type { Field } from "./domain/corrections";
import { isMasked } from "./domain/card";
import type { Kind, Row } from "./domain/bulk";
import { failureText } from "../../lib/refusal";
import { reasonLabel } from "../../lib/reason-codes";
import { continuityShape } from "./domain/group-transfer";
import { daysBetween, type VerbWhy } from "./domain/lifecycle";
import { tenure, type NextItem } from "./domain/roster";
import type { WorkRow } from "./domain/data-health";
import { retirementDate } from "./domain/employment";
import type { PlaceOption } from "./domain/register-place";

type Schemas = components["schemas"];

/** The account screens' words for their typed refusals (governance-01/22): `accounts.code.<code>`, else none. */
export const accountRefusal = (code: string) => {
  const id = `accounts.code.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};
/** Who changed the record first, and when, where that was found; `field` too, where it was that field for sure. */
export const conflictHead = (error: unknown, field: string) => {
  const by = foundChange(error);
  if (!by?.recorded_at) return t("empCard.conflict.head");
  const told = { actor: actor(by.actor_name ?? t("requestOutcome.other")), at: fmtDateTime(by.recorded_at) };
  return by.fields.length ? t("empCard.conflict.headBy", { ...told, field }) : t("empCard.conflict.headOf", told);
};
/** The same for a refusal over several fields, each named beside its own choice; another refusal keeps its own words. */
export const changedBy = (error: unknown) => {
  const by = foundChange(error);
  if (by?.recorded_at && by.fields.length) return t("requestOutcome.changed", { actor: actor(by.actor_name ?? t("requestOutcome.other")), at: fmtDateTime(by.recorded_at) });
  return error instanceof ApiError && error.lastChange ? conflictHead(error, "") : failureText(error);
};

type NextEvent = NonNullable<components["schemas"]["Employee"]["next_event"]>;
type Case = components["schemas"]["EmployeeExitCase"];

/** The nearest scheduled action as "<action> · <date>". */
export const nextEventText = (n: NextEvent) => t("people.nextEvent.value", { action: label(LIFECYCLE_EVENT, n.event_type), date: fmtDate(n.event_type === "TERMINATE" ? retirementDate(n.effective_date) : n.effective_date) });

/** A transfer's or promotion's reason code (or a rescission's) in words, before the note. */
const coded = (x: LifecycleEvent, comment: string) => {
  const domain = x.event_type === "TRANSFER" ? "lifecycle_transfer" : x.event_type === "PROMOTE" ? "lifecycle_promote" : "lifecycle_cancel";
  // Without a note the server stores the code as the comment too: say it once.
  return x.reason_code ? [reasonLabel(domain, x.reason_code), comment === x.reason_code ? "" : comment].filter(Boolean).join(" · ") : comment;
};

/** A detail line without the parts that say nothing: a note nobody wrote. */
const joined = (line: string) => line.split(" · ").filter((part) => part.trim()).join(" · ");

/** A transfer that moves the person to another workplace of their legal entity is a relocation, told as one. */
const relocates = (x: Pick<LifecycleEvent, "event_type" | "to_workplace_id">) => x.event_type === "TRANSFER" && Boolean(x.to_workplace_id);
/** Somebody without a department, or who already had this one, was given their place in it. */
const places = (x: Pick<LifecycleEvent, "event_type" | "to_workplace_id" | "from_org_unit" | "to_org_unit">) => x.event_type === "TRANSFER" && !x.to_workplace_id && Boolean(x.to_org_unit) && (!x.from_org_unit || x.from_org_unit === x.to_org_unit);
/** The receipt line a recorded lifecycle action reads with. */
export const receiptKey = <K extends string>(kind: K, out: Pick<LifecycleEvent, "event_type" | "to_workplace_id">) => relocates(out) ? "lifecycle.receipt.RELOCATE" as const : `lifecycle.receipt.${kind}` as const;
/** A receipt, and the present department when an order of a later day keeps the person there. */
export const withStay = (said: string, { kept }: Pick<LifecycleEvent, "kept">) =>
  kept?.length ? `${said} · ${t("people.receipt.stays", { unit: kept[0]?.value ?? "—" })}` : said;

/**
 * How the history tells one event: who did what (scheduled or done), when it applies, and its outcome. `byId` finds
 * the record a correction or rescission names (BW-11), and the record that voided this one.
 */
export function describeEvent(x: LifecycleEvent, name: string, byId: (id: string) => LifecycleEvent | undefined = () => undefined): { title: string; detail: string; state?: Labeled } {
  const v = {
    actor: actor(x.created_by_name),
    name,
    from: x.from_org_unit ?? "—",
    to: x.to_org_unit ?? "—",
    fromPosition: x.from_position ?? "—",
    toPosition: x.to_position ?? "—",
    returnDate: fmtDate(x.expected_return_date),
    endDate: fmtDate(x.contract_end_date),
    fromCompany: x.from_company ?? "—",
    toCompany: x.to_company ?? "—",
  };
  const comment = x.reason_withheld ? t("exit.reason.withheld") : coded(x, commentText(x.comment, x.comment_code));
  const date = fmtDate(x.event_type === "TERMINATE" || x.event_type === "OFFBOARD" ? retirementDate(x.effective_date) : x.effective_date);
  if (x.event_type === "RESCIND") {
    const voided = x.voids_event_id ? byId(x.voids_event_id) : undefined;
    return { title: t("people.event.RESCIND", { ...v, action: voided ? label(LIFECYCLE_EVENT, voided.event_type) : "—", date }), detail: joined(t("people.event.detail", { date, comment })) };
  }
  // Applied events read as done; the rest were scheduled (and are pending, withdrawn or failed).
  const scheduledKinds = ["TRANSFER", "GROUP_TRANSFER", "PROMOTE", "LEAVE_OF_ABSENCE", "RETURN_FROM_LEAVE", "CONTRACT_RENEWAL", "TERMINATE"] as const;
  const kind = scheduledKinds.find((k) => k === x.event_type);
  const verb = relocates(x) ? "RELOCATE" : places(x) ? "PLACE" : kind;
  // A department moved to another workplace keeps its people's unit: name it once, as where they went.
  const once = relocates(x) && x.from_org_unit === x.to_org_unit;
  if (x.state !== "APPLIED" && kind) {
    const detail =
      x.state === "SCHEDULED" ? t("people.event.detail.scheduled", { date, comment })
      : x.state === "CANCELLED"
        ? x.superseded_by
          ? t("people.event.detail.superseded", { date, comment })
          : t("people.event.detail.cancelled", { date, actor: actor(x.cancelled_by_name), at: fmtDateTime(x.cancelled_at), reason: x.cancel_reason ? reasonLabel("lifecycle_cancel", x.cancel_reason) : "—" })
      : t("people.event.detail.failed", { date, reason: failureReason(x) });
    return { title: t(`people.event.scheduled.${verb ?? kind}`, v), detail: x.leave_type && labeled(LEAVE_TYPE, x.leave_type).code ? `${detail} · ${label(LEAVE_TYPE, x.leave_type)}` : joined(detail), state: labeled(LIFECYCLE_STATE, x.state) };
  }
  // A scheduled action that took effect did so on its date, by the scheduler: the recorder only scheduled it.
  const title =
    verb && x.applied_at ? t(once ? "people.event.applied.RELOCATE.to" : `people.event.applied.${verb}`, { ...v, date })
    : t(x.event_type === "LEAVE_OF_ABSENCE" && x.expected_return_date ? "people.event.LEAVE_OF_ABSENCE.return" : once ? "people.event.RELOCATE.to" : `people.event.${verb ?? x.event_type}`, v);
  const group = x.group_transfer;
  const base = x.leave_type
    ? t("people.event.detail.leave", { date, type: label(LEAVE_TYPE, x.leave_type), comment })
    : group ? groupDetail(group, { date, consent: fmtDate(group.consent_date), comment })
    : t("people.event.detail", { date, comment });
  const detail = joined(x.voids_event_id ? `${base} · ${t("people.event.detail.correction")}` : base);
  if (x.voided_by) {
    const by = byId(x.voided_by);
    return { title, detail, state: { label: t(by?.event_type === "RESCIND" ? "people.event.state.rescinded" : "people.event.state.corrected"), tone: "neutral" } };
  }
  return { title, detail };
}

/**
 * Why a scheduled event could not apply: the server's reason (localized like any error message), else
 * catalog copy for the known codes.
 */
const failureReason = (x: LifecycleEvent) => {
  if (x.reason_withheld) return t("exit.reason.withheld");
  if (x.failure_reason) return x.failure_reason;
  const known = ["invalid_transition", "lifecycle_noop", "conflict", "validation"] as const;
  const code = known.find((k) => k === x.failure_code);
  return code ? t(`people.event.failure.${code}`) : (x.failure_code ?? "—");
};

/**
 * How the history tells the HR confirmation: it exited the employee (applied, or a legacy case with no
 * event state), scheduled the exit (pending or later withdrawn), or scheduled one that failed to apply.
 */
export const hrConfirmedTitle = (state: Case["exit_event_state"]) =>
  state === "APPLY_FAILED" ? "exit.event.hrConfirmed.failed"
  : state === "SCHEDULED" || state === "CANCELLED" ? "exit.event.hrConfirmed.scheduled"
  : "exit.event.hrConfirmed";

/** Shrink-only compatibility for the one legacy system sentence; new writers use codes. */
export const LEGACY_SYSTEM_COMMENTS = { "Created through People & Workforce": "created_by_registration" } as const;
export function commentText(comment: string | null | undefined, code?: string | null) {
  const system = code ?? (comment && Object.hasOwn(LEGACY_SYSTEM_COMMENTS, comment) ? LEGACY_SYSTEM_COMMENTS[comment as keyof typeof LEGACY_SYSTEM_COMMENTS] : undefined);
  return system === "created_by_registration" ? t("person.event.systemComment.created") : comment ?? "";
}

/** A business date in sentences and the next box, with its weekday. */
export const fmtDay = (d: string) => fmtDate(d, { weekday: "short" });
/** A business date without a weekday. */
export const fmtDayShort = (d: string) => fmtDate(d);
/** The history gutter uses the same full business-date format as every other surface. */
export const fmtGutter = (d: string, _today: string) => fmtDate(d, { weekday: "short" });
/** Distance from today, in the date field's words: D-n, today, n days ago. */
export const fmtRel = (d: string, today: string) => relDays(daysBetween(today, d));

/** Why some verbs are unavailable, as one line naming them all (transfer and promotion: not while on leave). */
export const whyText = (why: VerbWhy, verbs: readonly string[]) =>
  t(`person.verb.why.${why.kind}`, { verbs: verbs.join("·"), date: why.kind === "exitScheduled" ? fmtDay(why.date) : "" });
/** Calendar days as the date field says them: today, D-n, n days ago. */
export const relDays = (days: number) => (days === 0 ? t("uiDate.today") : days > 0 ? t("uiDate.ahead", { days }) : t("uiDate.ago", { days: -days }));

/** A roster "next" item as text, and its tone (a failure or a contract already over is danger, one ending soon warn). */
export function nextText(i: NextItem): { text: string; tone?: "danger" | "warn" } {
  if (i.kind === "failed") return { text: t("roster.next.failed", { action: label(LIFECYCLE_EVENT, i.event) }), tone: "danger" };
  if (i.kind === "event") return { text: t("roster.next.event", { action: label(LIFECYCLE_EVENT, i.event), date: fmtDate(i.date), rel: relDays(i.days) }) };
  if (i.kind === "return") return { text: t("roster.next.return", { date: fmtDate(i.date), rel: relDays(i.days) }), tone: i.days < 0 ? "warn" : undefined };
  return i.days < 0 ? { text: t("roster.next.expired"), tone: "danger" } : { text: t("roster.next.contract", { rel: relDays(i.days) }), tone: "warn" };
}

/** The hire date with whole years (or months in the first year) served; "starts later" before it. */
export function hiredText(hire: string | null | undefined, today: string) {
  if (!hire) return "—";
  const n = tenure(hire, today);
  const served = !n ? t("roster.tenure.future") : n.years ? t("roster.tenure.years", { years: n.years }) : t("roster.tenure.months", { months: n.months });
  return `${fmtDate(hire)} · ${served}`;
}

// --- BW-17 change requests ---
type Employee = components["schemas"]["Employee"];

export const kindText = (k: ChangeRequest["kind"]) => codeText(`requests.kind.${k}`, k);
/** A request reason code as readable copy, falling back to free-text reasons or enum.unknown. */
export const reasonText = (code: string) =>
  codeText(`requests.reason.${code}`, /^[A-Z][A-Z0-9_]*$/.test(code) ? t("enum.unknown") : code);
/** A request status in words and its tone. */
export const statusOf = (s: ChangeRequest["status"]) => labeled(CHANGE_REQUEST_STATUS, s);
/** Who the request is about: server-joined subject name/number with safe fallback for legacy callers or unknown types. */
export const subjectText = (r: ChangeRequest, e?: Employee) => {
  if (r.subject_type === "EMPLOYEE") {
    const name = r.subject_name?.trim() || e?.name;
    const number = r.subject_number?.trim() || e?.employee_number;
    return name ? `${name} (${number || "—"})` : t("requests.subject.loading");
  }
  const typeLabel = codeText(`requests.subject.${r.subject_type}`, r.subject_type);
  const name = r.subject_name?.trim();
  return name ? `${typeLabel} · ${name}` : typeLabel;
};

/** A corrected value as people read it. */
export const valueText = (f: Field, v: unknown) =>
  v == null || v === "" ? "—"
  : f === "phone" ? (isMasked(String(v)) ? String(v) : phoneDisplay(String(v)))
  : f === "hire_date" ? fmtDate(String(v))
  : f === "employment_type" ? label(EMPLOYMENT_TYPE, String(v))
  : f === "base_pay" ? fmtKrw(String(v))
  : String(v);

/** Every field a correction request asks to change, with the value as the list serves it (personal ones masked). */
export const requestedChanges = (r: ChangeRequest): components["schemas"]["ChangeRequestValues"]["changes"] =>
  Object.entries((r.payload as { changes?: Record<string, unknown> }).changes ?? {}).map(([field, after]) => ({ field, after }));
/** Who a sheet is about, under its title: employee number, unit and position (those on record). */
export const whoLine = (e: { employee_number?: string | null; org_unit?: string | null; position?: string | null }) =>
  [e.employee_number, e.org_unit, e.position].filter(Boolean).join(" · ");
/** Where a person named without their record works, widest first. */
export const namePlace = (p: components["schemas"]["EmployeeName"]) => [p.company, p.worksite_name, p.org_unit].filter(Boolean).join(" › ");
/** A workplace placement can be direct, without a department binding. */
export const moveOrigin = (e: Pick<components["schemas"]["Employee"], "org_unit_id" | "org_unit" | "workplace_id">, unit?: components["schemas"]["OrgUnitHead"]) =>
  e.workplace_id && (!e.org_unit_id || unit?.kind === "SITE") ? t("lifecycle.changes.siteDirect") : e.org_unit ?? "—";
/** A source value of an import as quoted on the unplaced screen (spec E8), or that the file gave none. */
export const sourceText = (v: string) => (v ? t("unplaced.value", { value: v }) : t("unplaced.noValue"));

/** Why the server refused a batch or one person of it, in this page's words, if it has them. */
export const bulkRefusal = (code: string): string | undefined => (isMessageId(`bulk.refusal.${code}`) ? t(`bulk.refusal.${code}` as never) : undefined);

/** Why a bulk line cannot be recorded, in words. */
export const bulkProblemText = (r: Row, kind: Kind | null): string | undefined => {
  switch (r.problem) {
    case undefined: return undefined;
    // A picked person no longer listed: no employee number was pasted, so say so in roster terms.
    case "notFound": return t(r.line ? "bulk.line.notFound" : "bulk.line.gone");
    case "nameMismatch": return t("bulk.line.nameMismatch", { name: r.employee?.name ?? "" });
    case "unitAmbiguous": return t("bulk.line.unitAmbiguous", { count: r.candidates?.length ?? 0 });
    case "targetMissing": return t(kind === "PROMOTE" ? "bulk.line.targetMissing.PROMOTE" : "bulk.line.targetMissing.TRANSFER");
    default: return t(`bulk.line.${r.problem}`);
  }
};

/** A bulk-correction refusal code in catalog words (the server's message is English and not shown). */
export const refusedText = (code: string) => (isMessageId(`common.failed.code.${code}`) ? t(`common.failed.code.${code}` as never) : t("bulkGrid.rowRefused"));
/** Why someone cannot be placed, with what to do: the placement's own words, else the shared ones. */
export const placeRefusalText = (code: string, fromHire: boolean) => (fromHire && code === "effective_date_before_hire" ? t("unplaced.why.setup.effective_date_before_hire") : isMessageId(`unplaced.why.${code}`) ? t(`unplaced.why.${code}` as never) : refusedText(code));

/** Who of `people`, placed at one of `places` from their hire date, starts on another day, and why: said before anything is recorded. */
export function startNotes(people: readonly Schemas["Employee"][], places: readonly (PlaceOption | undefined)[], entities: readonly Schemas["LegalEntity"][]) {
  const sites = new Map(places.flatMap((p) => (p?.workplaceId ? [[p.workplaceId, p.site] as const] : [])));
  const later = [...sites].flatMap(([id, site]) => {
    const opens = entities.flatMap((e) => e.workplaces).find((w) => w.id === id)?.placement_admits_from;
    const n = opens ? people.filter((e) => e.hire_date && e.hire_date < opens).length : 0;
    return opens && n ? [t("unplaced.opensLater", { site, date: fmtDate(opens), n })] : [];
  });
  const n = people.filter((e) => !e.hire_date).length;
  return n ? [...later, t("unplaced.noHire", { n })] : later;
}

/**
 * A catalog id built from server codes and field keys (`empRec.education.level.BACHELOR`): the code sets are the
 * server's enums, mirrored in the ko/en catalogs; an id that drifts renders as itself (visible, never a crash).
 */
export const tx = (id: string, values?: Record<string, string | number>) => t(id as MessageId, values);

/** A reservation said as the change it makes: a duty title appointed, a grade promoted; other acts by their name. */
export function plannedWhat(p: LifecycleEvent, title: (id: string | null | undefined) => string | undefined) {
  const to = p.event_type === "APPOINT" ? title(p.to_position_kind_id) : p.event_type === "PROMOTE" ? title(p.to_grade_id) ?? p.to_position : undefined;
  return to ? t(`empCard.next.${p.event_type === "APPOINT" ? "appoint" : "promote"}`, { to }) : label(LIFECYCLE_EVENT, p.event_type);
}

/** What an act changed, as before → after (lead → foreman, team 2 → team 1, childcare leave → back on a date); "" when it names nothing. */
export function eventWhat(x: LifecycleEvent, title: (id: string | null | undefined) => string | undefined) {
  const arrow = (from: string | null | undefined, to: string | null | undefined) => (from || to ? t("empCard.spine.arrow", { from: from || "—", to: to || "—" }) : "");
  const what =
    x.event_type === "APPOINT" ? arrow(title(x.from_position_kind_id), title(x.to_position_kind_id)) || x.to_job || ""
    : x.event_type === "PROMOTE" ? x.to_grade_id ? t("empCard.spine.grade", { change: arrow(title(x.from_grade_id), title(x.to_grade_id)) }) : arrow(x.from_position, x.to_position)
    : x.event_type === "TRANSFER" ? places(x) ? x.to_org_unit! : arrow(x.from_org_unit, x.to_org_unit)
    : x.event_type === "GROUP_TRANSFER" ? arrow(x.from_company, x.to_company)
    : x.event_type === "LEAVE_OF_ABSENCE" ? [x.leave_type && label(LEAVE_TYPE, x.leave_type), x.expected_return_date && t("empCard.spine.back", { date: fmtDate(x.expected_return_date) })].filter(Boolean).join(" → ")
    : x.event_type === "EMPLOYMENT_TYPE_CHANGE" ? arrow(x.from_employment_type && label(EMPLOYMENT_TYPE, x.from_employment_type), x.to_employment_type && label(EMPLOYMENT_TYPE, x.to_employment_type))
    : x.event_type === "RETURN_FROM_LEAVE" ? t("empCard.spine.returned", { unit: x.to_org_unit ?? x.from_org_unit ?? "—" })
    : "";
  return what;
}

/** The spine's short line (E2): the act, then what it changed — "appointment · lead → foreman", "transfer · team 2 → team 1". */
export function eventLine(x: LifecycleEvent, title: (id: string | null | undefined) => string | undefined) {
  const what = eventWhat(x, title);
  return what ? t("empCard.spine.line", { act: label(LIFECYCLE_EVENT, x.event_type), what }) : null;
}

/** The field an act changed, as the card names it (unit, grade, duty title, status…); null for an act that is not one field. */
export function eventField(x: LifecycleEvent): string | null {
  const key =
    x.event_type === "TRANSFER" || x.event_type === "GROUP_TRANSFER" ? "unit"
    : x.event_type === "PROMOTE" ? (x.to_grade_id ? "grade" : "position")
    : x.event_type === "APPOINT" ? (x.to_position_kind_id ? "title" : x.to_job_family_id && !x.to_job_id && !x.to_job ? "family" : "job")
    : x.event_type === "EMPLOYMENT_TYPE_CHANGE" ? "type"
    : x.event_type === "LEAVE_OF_ABSENCE" || x.event_type === "RETURN_FROM_LEAVE" || x.event_type === "TERMINATE" ? "status"
    : x.event_type === "ONBOARD" ? "hire"
    : null;
  return key && t(`empCard.f.${key}`);
}
type GroupFacts = NonNullable<LifecycleEvent["group_transfer"]>;

/** A group transfer's history line: one phrase when every dimension went the same way, else each named. */
function groupDetail(g: GroupFacts, v: { date: string; consent: string; comment: string }) {
  const shape = continuityShape(g);
  if (shape !== "MIXED") return t(`people.event.detail.group.${shape}`, v);
  const word = (x: string | undefined) => t(`people.event.group.${x === "CARRIED" ? "CARRIED" : x === "RESTART" ? "RESTART" : "SETTLED"}`);
  return t("people.event.detail.group.MIXED", { ...v, severance: word(g.continuity), leave: word(g.annual_leave_continuity), service: word(g.seniority_continuity) });
}

export { catalogRefusal as lifecycleTrailError } from "../../lib/refusal";
export { ownerLabel, trailItemLabel, trailText } from "./ui/trail-text";
export function pasteSkippedText(result: { readOnly: number; outside: number; kept?: number } | null, unknown: readonly string[] = [], above: readonly string[] = []): string | null {
  const named = unknown.filter(Boolean), untitled = unknown.length - named.length;
  if (!result || result.readOnly + result.outside + (result.kept ?? 0) + unknown.length + above.length === 0) return null;
  return [
    t("bulkGrid.paste.skipped", { kept: 0, ...result }), named.length && t("bulkGrid.paste.unknown", { columns: named.join(", ") }),
    untitled && t("bulkGrid.paste.untitled", { n: untitled }), above.length && t("bulkGrid.paste.above", { n: above.length, text: above.join(", ") }),
  ].filter(Boolean).join(" · ");
}
export { trailGroup } from "./domain/trail-group";
export function severanceLabel(eligibility: IneligibleSeverance): string {
  const { num, den } = eligibility.threshold;
  const threshold = num % den === 0 ? fmtNumber(num / den) : `${fmtNumber(num)}/${fmtNumber(den)}`;
  return t(eligibility.reason === "UNDER_SERVICE_YEARS" ? "exit.settlement.notEligible.serviceYears" : "exit.settlement.notEligible.weeklyHours", { threshold });
}

/** What a contract pays: the recorded amount, that none is set yet, or that this reader may not see it. */
export const contractPay = (c?: Contract) =>
  c?.pay_undetermined ? t("facts.pay.undetermined") : c?.wage_won == null || !c.pay_unit ? t("facts.pay.withheld") : t("facts.contracts.wage", { unit: label(PAY_UNIT, c.pay_unit), amount: fmtNumber(c.wage_won) });

/** A contract row's working day, or that it records none, so a daily wage assumes a standard week; null with no working week. */
export function workingDayText(c: Pick<Contract, "weekly_minutes" | "daily_minutes" | "scheduled_days_per_week" | "weekly_paid_minutes">): string | null {
  if (c.weekly_minutes == null) return null;
  const { daily_minutes: daily, scheduled_days_per_week: days, weekly_paid_minutes: paid } = c;
  return daily != null && days != null && paid != null ? t("facts.contracts.day", { daily: fmtMinutes(daily), days, paid: fmtMinutes(paid) }) : t("facts.contracts.dayNotRecorded");
}

/** The refusals the correction sheet words itself, each with what to do instead. */
const HIRE_REFUSAL: Partial<Record<string, MessageId>> = { pre_hire_hire_date_needs_start: "empFix.hire.preHireStart", hire_date_after_contract_end: "empFix.hire.afterContractEnd", hire_date_after_first_placement_end: "empFix.hire.afterFirstPlacementEnd", hire_date_overlaps_earlier_placement: "empFix.hire.overlapsEarlierPlacement", hire_date_payroll_closed: "empFix.hire.payrollClosed", job_title_unknown: "empFix.catalog.unavailable" };
export const refusalText = (code: string) => { const id = HIRE_REFUSAL[code]; return id && t(id); };

type TitleLabels = Partial<Pick<components["schemas"]["Employee"], "job_title_label" | "position_kind_label" | "grade_label">>;

/** The title, position kind and grade in effect, each from the label the read sends, in that order; none stands in for another. */
export function titleSlots(e: TitleLabels) {
  return (["TITLE", "POSITION", "GRADE"] as const).flatMap(kind => {
    const value = { TITLE: e.job_title_label, POSITION: e.position_kind_label, GRADE: e.grade_label }[kind];
    return value ? [{ kind, label: t(`enum.jobTitleKind.${kind}`), value }] : [];
  });
}

/** The same slots on one line, for a head or a summary. */
export const titleLine = (e: TitleLabels) => titleSlots(e).map(slot => slot.value).join(" · ");

/** A missing detail as the data check names it; a newer server's detail shows its code rather than nothing. */
export const healthField = (field: string) => t(`dataHealth.field.${field}` as "dataHealth.field.birth");

export const healthStep = (row: Pick<WorkRow, "step" | "pay_month">) =>
  row.pay_month && (row.step === "PAYDAY" || row.step === "ATTENDANCE_CUTOFF")
    ? t(`dataHealth.stepIn.${row.step}`, { month: fmtMonth(row.pay_month, "name") })
    : t(`dataHealth.step.${row.step}` as "dataHealth.step.RECORD");

/** What sets the day: the insurer's report, the pay group's calendar or the contract. */
export const healthBasis = (row: WorkRow) =>
  row.insurer ? label(INSURER, row.insurer as (typeof INSURER.values)[number]) : row.pay_group ?? (row.step === "CONTRACT_END" ? t("empCard.f.contractEnd") : null);
