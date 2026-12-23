// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { phoneE164 } from "../../../lib/pure/formats";
import { todayKst } from "../../../lib/pure/today";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { myAccessQuery } from "../../../reference/authz/api";
import { checklistRef, entitiesRef, orgStructureRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { duplicateCandidates, problemOf } from "../api";
import { birthFromNumber, EMPTY, gaps, nextPerson, NO_PICK, type Draft, type DupPick } from "../domain/register";
import { placeOptions, resolvePlace, workplaceChoices } from "../domain/register-place";
import { missedNumberText } from "../present";
import { useRegister, type NumberHolder } from "./use-register";
import { receipts } from "./use-register-receipts";

/** The name field, once the fields under `body` are drawn. */
export const focusFirstInput = (body: RefObject<HTMLElement | null>) => void requestAnimationFrame(() => body.current?.querySelector<HTMLElement>("input")?.focus());
const focusGap = (root: HTMLElement | null) =>
  requestAnimationFrame(() => root?.querySelector<HTMLElement>('[aria-invalid="true"], [data-invalid] input, [data-invalid] button, [data-invalid] [role="radio"]')?.focus());

/**
 * One registration as a form holds it, whichever way it is drawn (the sheet over the roster, the page on a desktop): the
 * draft and its gaps, the registration number beside it, the duplicate answer, the send and what follows it. `goesOn`:
 * whether the form starts out staying open for the next person; setup, which registers many in a row, always does.
 */
export function useRegisterForm({ preset, goesOn = false, onClose, onOpen, onRehire }: {
  preset?: string;
  goesOn?: boolean;
  onClose: () => void;
  onOpen: (id: string) => void;
  onRehire: (id: string) => void;
}) {
  const [chosen, setCreateMore] = useState<boolean | null>(null);
  const today = todayKst();
  const unitsQ = useQuery({ ...unitsQuery, refetchOnMount: "always" });
  const units = unitsQ.data?.items ?? [];
  const unitsRead = unitsQ.isSuccess && !unitsQ.isFetching;
  const entitiesQ = useQuery(entitiesRef);
  const rootsQ = useQuery({ ...orgStructureRef, retry: false });
  const entities = entitiesQ.data?.items ?? [];
  const roots = rootsQ.data?.entities ?? [];
  const placesRead = unitsRead && !entitiesQ.isPending && !entitiesQ.isFetching && !rootsQ.isPending && !rootsQ.isFetching;
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  const createMore = chosen ?? (goesOn || setup);
  /** The element that holds every field, the duplicate question included: a refused send focuses its first gap. */
  const body = useRef<HTMLDivElement>(null);
  const [d, setD] = useState<Draft>(() => ({ ...EMPTY, unitId: preset ?? "" }));
  // What the form opened with, or went on to the next person with: typed past it, closing asks first.
  const [opening, setOpening] = useState(d);
  const [tried, setTried] = useState(false);
  const [pick, setPick] = useState<DupPick>(NO_PICK);
  /** Counts the people this form went on from: each starts at the name. */
  const [turn, setTurn] = useState(0);
  // The route waited for this read before opening the form.
  const access = useQuery({ ...myAccessQuery, refetchOnMount: false }).data;
  const tenantWide = access !== undefined && accessRefusal(access, { domain: "hr_basic", level: "edit", tenant: true }) === null;
  // The server takes an account from whoever may edit access.
  const canInvite = access !== undefined && accessRefusal(access, { domain: "access", level: "edit" }) === null;
  const options = placeOptions(units, roots, entities, d.where, tenantWide);
  const place = resolvePlace(options.find((o) => o.unit.id === d.unitId), entities, d.workplaceId);
  const beforeOpening = Boolean(d.hire && place?.opensOn && d.hire < place.opensOn);
  // The registration number stays out of the draft (and so out of the command's input), as the card's own entry keeps it.
  // Recording one takes the tenant-wide directory grant (hr_basic edit, as Cedar maps it) the server checks; without it
  // the field is left out.
  const canRecord = tenantWide;
  const [numberShown, setNumberShown] = useState("");
  const digits = useRef("");
  const halted = useRef<unknown>(undefined);
  const number: NumberHolder = { digits, halted, taken: () => setNumberShown("") };
  // The birth date last put in the field from a number, so a corrected number moves it and a typed one is kept.
  const filledBirth = useRef("");
  const g = gaps(d, phoneE164(d.phone) !== null, !place || place.branchId !== null, numberShown);
  if (beforeOpening && !g.includes("hire")) g.push("hire");
  const knownGaps = g.filter((x) => placesRead || x !== "workplace");
  const shown = new Set(tried ? knownGaps : []);
  const placeText = place?.site && place.unit.kind !== "SITE" ? `${place.site} › ${place.unit.name}` : (place?.unit.name ?? "");

  const reg = useRegister(d, place, number, ({ out, missed }, { next }) => {
    const e = out.employee;
    receipts.push({ id: e.id, name: e.name, number: e.employee_number ?? "", updatedAt: e.updated_at, undoable: setup && tenantWide, warnings: out.warnings, missedNumber: missed && missedNumberText(missed), at: [placeText, fmtDate(d.hire)].filter(Boolean).join(" · ") });
    filledBirth.current = "";
    setPick(NO_PICK);
    setTried(false);
    if (!next) return onClose();
    const fresh = nextPerson(d, new Set());
    setOpening(fresh);
    setD(fresh);
    setTurn((n) => n + 1);
  });
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => {
    if (openingRefused) reg.reset();
    setD((x) => ({ ...x, [k]: v }));
  };
  const setNumber = (typed: string) => {
    const born = birthFromNumber(d.birth, filledBirth.current, typed);
    if (born !== null) set("birth", (filledBirth.current = born));
    digits.current = typed;
    setNumberShown(typed);
  };
  const cands = duplicateCandidates(reg.error);
  const openingRefused = problemOf(reg.error)?.code === "workplace_not_open_on_date";
  const hireRefusal = beforeOpening || openingRefused
    ? place?.opensOn ? t("register.err.beforeOpening", { site: place.site, date: fmtDate(place.opensOn) }) : t("register.err.beforeOpeningUnknown")
    : null;

  const queued = useRef<boolean | null>(null);
  const submit = (next: boolean) => {
    if (reg.isChecking) return reg.check();
    setTried(true);
    if (knownGaps.length > 0 || hireRefusal || reg.isPending) { focusGap(body.current); return; }
    if (d.unitId && !placesRead) { queued.current = next; return; }
    if (cands.length === 0) { reg.mutate({ next }, { onError: (e) => duplicateCandidates(e).length > 0 && setTried(false) }); return; }
    if (pick.verdict === "same") { onOpen(cands[0]!.employee_id); return; }
    if (pick.verdict === "rehire") { onRehire(cands.find((c) => c.remedy === "rehire")!.employee_id); return; }
    if (pick.verdict !== "other" || !pick.code) { focusGap(body.current); return; }
    reg.mutate({ next, override: { candidate_ids: cands.map((c) => c.employee_id), reason_code: pick.code, note: pick.note.trim() || undefined } });
  };
  const latest = useRef(submit);
  useLayoutEffect(() => void (latest.current = submit));
  useEffect(() => {
    if (queued.current === null || !placesRead) return;
    const next = queued.current;
    queued.current = null;
    latest.current(next);
  });

  const incomplete: true | undefined = (cands.length > 0 && (!pick.verdict || (pick.verdict === "other" && !pick.code))) ? true : undefined;
  return {
    body, turn, today, d, set, numberShown, setNumber: canRecord ? setNumber : undefined,
    units, entities, options, place, placeText, placesRead, setup, tenantWide, canInvite,
    workplaces: placesRead && place && !place.own ? workplaceChoices(entities) : [],
    gaps: g, tried, shown, hireRefusal, openingRefused, status: d.hire > today ? t("register.foot.statusFuture") : t("register.foot.statusNow"),
    cands, pick, setPick, incomplete, reg, onClose,
    createMore, setCreateMore, submit: () => submit(createMore),
    dirty: numberShown !== "" || JSON.stringify(d) !== JSON.stringify(opening),
    mine: { name: d.name.trim(), birth: d.birth, place: place ? `${place.site} › ${place.unit.name}` : "", hire: d.hire, status: d.hire > today ? t("register.foot.statusFuture") : t("register.foot.statusNow"), number: d.numberMode === "manual" ? d.number : null },
  };
}
export type RegisterForm = ReturnType<typeof useRegisterForm>;
