import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { lazy, Suspense, useRef, useState } from "react";
import { useKeys } from "../../../lib/react/use-keys";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { readGroup } from "../../../lib/react/query-view";
import { unitsQuery } from "../../../reference/org/api";
import { unitPath } from "../../../reference/org/present";
import { checklistRef, entitiesRef, orgStructureRef } from "../../../reference/entity/api";
import { phoneE164 } from "../../../lib/pure/formats";
import { todayKst } from "../../../lib/pure/today";
import { parseTyped } from "../../../ui/date/days";
import { useMountFocus } from "../../../ui/page/use-mount-focus";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { duplicateCandidates } from "../api";
import { birthDate, comparedWith, EMPTY, gaps, isCarried, nextPerson, NO_PICK, type CarryKey, type Draft, type DupPick } from "../domain/register";
import { placeOptions, resolvePlace } from "../domain/register-place";
import { placeText } from "./register-text";
import { receipts } from "./use-register-receipts";
import { type RunRow } from "./register-run-table";
import { useRegister, useUndoRegister } from "./use-register";

const RegisterRunConsole = lazy(() => chunk(import("./register-run-console")).then((m) => ({ default: m.RegisterRunConsole })));

/**
 * /people/run, registration in a row (spec E3-run): one row per person, typed left to right and saved with ⌘↵ straight into the
 * next row. Carry chips (all off at first) keep a value for the next people of this run. The same rules as the sheet:
 * nothing preselected, every gap named and focused, a possible duplicate stops the row until the user says who it is.
 */
export function RegisterRunPage() {
  return <AccessGate domain="hr_basic" level="edit"><RegisterRun /></AccessGate>;
}

/** "A › B › unit" → "unit · A › B": the place a person goes to, readable when its cell cuts it short. */
const unitFirst = (path: string) => {
  const parts = path.split(" › ");
  return parts.length > 1 ? `${parts.at(-1)} · ${parts.slice(0, -1).join(" › ")}` : path;
};

export function RegisterRun() {
  const nav = useNavigate();
  const today = todayKst();
  const unitsQ = useQuery({ ...unitsQuery, refetchOnMount: "always" });
  const units = unitsQ.data?.items ?? [];
  const entitiesQ = useQuery(entitiesRef);
  const entities = entitiesQ.data?.items ?? [];
  const roots = useQuery({ ...orgStructureRef, retry: false }).data?.entities ?? [];
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  // Only places a person can be registered at are offered (a unit with a registered workplace and its branch).
  const all = placeOptions(units, roots, entities, null);
  const options = all.filter((o) => resolvePlace(o, entities, "")?.branchId);
  const [d, setD] = useState<Draft>(EMPTY);
  const [from, setFrom] = useState<Draft | null>(null);
  const [hireText, setHireText] = useState("");
  const [carry, setCarry] = useState<ReadonlySet<CarryKey>>(new Set());
  const [rows, setRows] = useState<RunRow[]>([]);
  const [showAll, setShowAll] = useState(false);
  const [tried, setTried] = useState(false);
  const [pick, setPick] = useState<DupPick>(NO_PICK);
  const [dups, setDups] = useState(0);
  const finishing = useRef(false);
  const body = useRef<HTMLDivElement>(null);
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v, ...(k === "unitId" && { where: v ? "unit" : null }) }));
  const onHire = (text: string) => {
    setHireText(text);
    const p = parseTyped(text);
    set("hire", "date" in p ? p.date : "");
  };
  const chosen = options.find((o) => o.unit.id === d.unitId);
  const place = resolvePlace(chosen, entities, "");
  const g = gaps(d, phoneE164(d.phone) !== null, true);
  const focusName = () => requestAnimationFrame(() => body.current?.querySelector<HTMLElement>('[data-run="name"]')?.focus());
  const focusFirst = () => requestAnimationFrame(() => body.current?.querySelector<HTMLElement>('[aria-invalid="true"], [data-invalid] input')?.focus());
  const placeName = (o = chosen) => (o ? placeText(units, o) : "");

  // The run's table has no registration number column; the card records it.
  const reg = useRegister(d, place, { digits: { current: "" }, halted: { current: undefined } }, ({ out }) => {
    const e = out.employee;
    receipts.push({ id: e.id, name: e.name, number: e.employee_number ?? "", updatedAt: e.updated_at, undoable: setup, warnings: out.warnings });
    setRows((rs) => [...rs, { id: e.id, n: rs.length + 1, name: e.name, birth: birthDate(d) ?? "", number: e.employee_number ?? "", type: d.type ?? "", place: chosen?.unit.name ?? "", hire: d.hire, phone: d.phone, position: d.position, pay: d.pay, updatedAt: e.updated_at, undone: false }]);
    setPick(NO_PICK);
    setTried(false);
    if (finishing.current) return void nav({ to: "/people", search: {} });
    const next = nextPerson(d, carry);
    setFrom(d);
    setD(next);
    setHireText(next.hire);
    focusName();
  });
  const undo = useUndoRegister();
  const cands = duplicateCandidates(reg.error);

  const save = (finish: boolean) => {
    finishing.current = finish;
    // An untouched entry row: finishing just leaves.
    if (finish && !d.name.trim() && !tried) return void nav({ to: "/people", search: {} });
    setTried(true);
    if (g.length > 0 || reg.isPending) return focusFirst();
    if (cands.length === 0) return reg.mutate({ next: !finish }, { onError: (e) => duplicateCandidates(e).length > 0 && (setDups((n) => n + 1), setTried(false)) });
    if (pick.verdict === "same") return void nav({ to: "/people/$id", params: { id: comparedWith(cands, pick)!.employee_id }, search: {} });
    if (pick.verdict === "rehire") return void nav({ to: "/people/$id", params: { id: comparedWith(cands, pick)!.employee_id }, search: { act: "rehire" } });
    if (pick.verdict !== "other" || !pick.code) return focusFirst();
    reg.mutate({ next: !finish, override: { candidate_ids: cands.map((c) => c.employee_id), reason_code: pick.code, note: pick.note.trim() || undefined } });
  };
  useKeys({ "registerRun.next": () => save(false), "registerRun.finish": () => save(true) });
  // The name takes focus as the page opens.
  useMountFocus(true, () => body.current?.querySelector<HTMLElement>('[data-run="name"]') ?? null);

  const undoRow = (r: RunRow) => undo.mutate({ id: r.id, updatedAt: r.updatedAt }, { onSuccess: () => (receipts.drop(r.id), setRows((rs) => rs.map((x) => (x.id === r.id ? { ...x, undone: true } : x)))) });
  // the run is undone row by row (no server batch id, EMP-UI 6); a failure stops it and names what is left.
  const undoAll = async () => {
    try {
      for (const r of rows.filter((x) => !x.undone)) await undo.mutateAsync({ id: r.id, updatedAt: r.updatedAt }).then(() => (receipts.drop(r.id), setRows((rs) => rs.map((x) => (x.id === r.id ? { ...x, undone: true } : x)))));
    } catch {
      // The refusal shows under the table (undo.error); the rows not yet undone stay as they are.
    }
  };
  const live = rows.filter((r) => !r.undone);
  const shownGaps = new Set(tried ? g : []);
  const title = chosen ? t("register.run.titleAt", { place: placeName() }) : t("register.run.title");
  const places = options.map((o) => ({ id: o.unit.id, text: unitFirst(entities.length > 1 ? placeText(units, o) : unitPath(units, o.unit)) }));
  const mine = { name: d.name.trim(), birth: d.birth, place: placeName(), hire: d.hire, status: t(d.hire > today ? "register.foot.statusFuture" : "register.foot.statusNow"), number: d.numberMode === "manual" ? d.number : null };

  return (
    <Suspense fallback={<ReadSkeleton layout="form" />}>
      <RegisterRunConsole
        q={readGroup([unitsQ, entitiesQ])}
        bodyRef={body}
        title={title}
        setup={setup}
        liveCount={live.length}
        chosenUnitName={chosen?.unit.name}
        chosenHeadcount={chosen?.unit.headcount}
        d={d}
        set={set}
        hireText={hireText}
        onHire={onHire}
        today={today}
        carry={carry}
        onCarry={setCarry}
        rows={rows}
        showAll={showAll}
        onShowAll={() => setShowAll(true)}
        places={places}
        options={options}
        carried={(k) => isCarried(d, from, k, carry)}
        shownGaps={shownGaps}
        tried={tried}
        gapList={g}
        cands={cands}
        mine={mine}
        pick={pick}
        onPick={setPick}
        regError={reg.error}
        undoError={undo.error}
        dups={dups}
        undoing={undo.isPending}
        onUndoRow={undoRow}
        onUndoAll={() => void undoAll()}
        onSave={save}
      />
    </Suspense>
  );
}
