import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { lazy, Suspense, useState } from "react";
import { useKeys } from "../../../lib/react/use-keys";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { readGroup } from "../../../lib/react/query-view";
import { unitsQuery } from "../../../reference/org/api";
import { unitPath } from "../../../reference/org/present";
import { entitiesRef } from "../../../reference/entity/api";
import { parseTyped } from "../../../ui/date/days";
import { wholeOf } from "../../../ui/number-field/whole-amount";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { birthDate, isCarried, type CarryKey, type Draft } from "../domain/register";
import { resolvePlace } from "../domain/register-place";
import { placeText } from "./register-text";
import { receipts } from "./use-register-receipts";
import { type RunRow } from "./register-run-table";
import { useUndoRegister } from "./use-register";
import { focusFirstInput, useRegisterFocus } from "./use-register-focus";
import { useRegisterForm } from "./use-register-form";

const RegisterRunConsole = lazy(() => chunk(import("./register-run-console")).then((m) => ({ default: m.RegisterRunConsole })));

/**
 * /people/run, registration in a row (spec E3-run): one row per person, typed left to right and saved with ⌘↵ straight into the
 * next row. Carry chips (all off at first) keep a value for the next people of this run. The same form as the page's and
 * the sheet's: nothing preselected, every gap named and focused, a possible duplicate stops the row until the user says who it is.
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
  const unitsQ = useQuery(unitsQuery);
  const entitiesQ = useQuery(entitiesRef);
  const [from, setFrom] = useState<Draft | null>(null);
  const [hireText, setHireText] = useState("");
  const [carry, setCarry] = useState<ReadonlySet<CarryKey>>(new Set());
  const [rows, setRows] = useState<RunRow[]>([]);
  const [showAll, setShowAll] = useState(false);
  const leave = () => void nav({ to: "/people", search: {} });
  const f = useRegisterForm({
    carry,
    onSaved: (e, d, unit) => {
      setRows((rs) => [...rs, { id: e.id, n: rs.length + 1, name: e.name, birth: birthDate(d) ?? "", number: e.employee_number ?? "", type: d.type ?? "", place: unit, hire: d.hire, phone: d.phone, position: d.position, pay: wholeOf(d.pay), updatedAt: e.updated_at, undone: false }]);
      setFrom(d);
      if (!carry.has("hire")) setHireText("");
    },
    onClose: leave,
    onOpen: (id) => void nav({ to: "/people/$id", params: { id }, search: {} }),
    onRehire: (id) => void nav({ to: "/people/$id", params: { id }, search: { act: "rehire" } }),
  });
  const { sending, taken, whenQuiet } = useRegisterFocus(f);
  const onHire = (text: string) => {
    setHireText(text);
    const p = parseTyped(text);
    f.set("hire", "date" in p ? p.date : "");
    f.setHireBegun("bad" in p);
  };
  // Only places a person can be registered at are offered (a unit with a registered workplace and its branch).
  const options = f.options.filter((o) => resolvePlace(o, f.entities, "")?.branchId);

  const save = (finish: boolean) => {
    // An untouched entry row: finishing just leaves.
    if (finish && !f.dirty) return leave();
    sending();
    f.send(!finish);
  };
  useKeys({ "registerRun.next": () => save(false), "registerRun.finish": () => save(true) });

  const undo = useUndoRegister();
  const undone = (id: string) => (receipts.drop(id), setRows((rs) => rs.map((x) => (x.id === id ? { ...x, undone: true } : x))));
  const undoRow = (r: RunRow) => {
    const pressed = document.activeElement;
    undo.mutate({ id: r.id, updatedAt: r.updatedAt }, { onSuccess: () => {
      undone(r.id);
      // The button goes with the undo; whoever moved on meanwhile keeps their field.
      if (document.activeElement === pressed) focusFirstInput(f.body);
    } });
  };
  // the run is undone row by row (no server batch id, EMP-UI 6); a failure stops it and names what is left.
  const undoAll = async () => {
    try {
      for (const r of rows.filter((x) => !x.undone)) await undo.mutateAsync({ id: r.id, updatedAt: r.updatedAt }).then(() => undone(r.id));
    } catch {
      // The refusal shows under the table (undo.error); the rows not yet undone stay as they are.
    }
  };
  const live = rows.filter((r) => !r.undone);
  const title = f.place ? t("register.run.titleAt", { place: placeText(f.units, f.place) }) : t("register.run.title");
  const places = options.map((o) => ({ id: o.unit.id, text: unitFirst(f.entities.length > 1 ? placeText(f.units, o) : unitPath(f.units, o.unit)), name: o.unit.name }));

  return (
    <Suspense fallback={<ReadSkeleton layout="form" />}>
      <RegisterRunConsole
        q={readGroup([unitsQ, entitiesQ])}
        form={f}
        onFocus={taken}
        whenQuiet={whenQuiet}
        title={title}
        liveCount={live.length}
        hireText={hireText}
        onHire={onHire}
        carry={carry}
        onCarry={setCarry}
        rows={rows}
        showAll={showAll}
        onShowAll={() => setShowAll(true)}
        places={places}
        carried={(k) => isCarried(f.d, from, k, carry)}
        undoError={undo.error}
        undoing={undo.isPending}
        onUndoRow={undoRow}
        onUndone={undone}
        onUndoAll={() => void undoAll()}
        onSave={save}
      />
    </Suspense>
  );
}
