import type { ComponentProps, KeyboardEvent, ReactNode } from "react";
import { Check } from "lucide-react";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { FORMATS } from "../../../lib/pure/formats";
import { label } from "../../../lib/labels";
import { modHint } from "../../../lib/mod-hint";
import { Button } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { Kbd } from "../../../ui/kbd/kbd";
import { wholeOf } from "../../../ui/number-field/whole-amount";
import { WholeInput } from "../../../ui/number-field/whole-input";
import { PathPicker, type PathOption } from "../../../ui/path-picker/path-picker";
import { Table, type Column } from "../../../ui/table";
import { EMPLOYMENT_TYPES, type CarryKey, type Draft, type EmploymentType, type Gap } from "../domain/register";
import s from "./register-run.module.css";

const TYPE = { type: "employmentType", values: EMPLOYMENT_TYPES };

/** One person registered in this run, as its row reads. */
export type RunRow = {
  id: string; n: number; name: string; birth: string; number: string; type: string; place: string; hire: string; phone: string; position: string; pay: string; updatedAt: string;
  /** Where their undo stands; "changed": by someone since they were registered, so only their record cancels it. */
  undo?: "sent" | "done" | "refused" | "changed";
  /** Why it left them registered. */
  why?: { code?: string; message?: string };
};
type Entry = { kind: "entry" };
type Line = (RunRow & { kind: "done" }) | Entry;

type Props = {
  rows: readonly RunRow[];
  /** How many of the oldest rows are folded. */
  folded: number;
  onShowAll: () => void;
  d: Draft;
  set: <K extends keyof Draft>(k: K, v: Draft[K]) => void;
  /** What the name's input does with pasted rows. */
  nameField?: ComponentProps<"input">;
  hireText: string;
  onHire: (text: string) => void;
  today: string;
  places: readonly PathOption[];
  carried: (k: CarryKey) => boolean;
  invalid: ReadonlySet<Gap>;
  undoable: boolean;
  /** The id of the text that says why no undo can be sent now. */
  undoWhy?: string;
  onUndo: (r: RunRow) => void;
  /** A row save beside the entry row; the Console page leaves it out, its action bar already registers the row. */
  onSave?: () => void;
};

/**
 * The run's rows (spec E3-run): each person registered so far (a check mark, the employee number the server gave, undo in the setup phase), the
 * older ones folded, then the entry row the next person is typed into. Carried values carry the carried tag
 * until edited. Tab moves cell to cell; Ctrl+; puts today into the start date.
 */
export function RunTable(p: Props) {
  const n = p.rows.length + 1;
  const done = p.rows.slice(p.folded);
  const lines: Line[] = [...done.map((r) => ({ ...r, kind: "done" as const })), { kind: "entry" }];
  const aria = (field: string) => t("register.run.cell", { n, field });
  const bad = (g: Gap) => p.invalid.has(g) || undefined;
  const tag = (k: CarryKey) => p.carried(k) && <span className={s.tag}>{t("register.run.carried")}</span>;
  const today = (e: KeyboardEvent) => {
    if (!e.ctrlKey || e.key !== ";") return;
    e.preventDefault();
    p.onHire(p.today);
  };
  const col = (header: string, read: (r: RunRow) => ReactNode, entry: () => ReactNode, fit = false): Column<Line> => ({
    header,
    fit,
    cell: (l) => (l.kind === "done" ? <span className={l.undo === "done" ? s.undone : undefined}>{read(l)}</span> : entry()),
  });
  const columns: Column<Line>[] = [
    { header: t("register.run.col.n"), fit: true, cell: (l) => <span className={s.n}>{l.kind === "done" ? l.n : n}</span> },
    {
      header: t("register.run.col.name"),
      cell: (l) =>
        l.kind === "done" ? (
          <span className={`${s.done} ${l.undo === "done" ? s.undone : ""}`}>{l.undo !== "done" && <Check size={14} aria-hidden />}{l.name}</span>
        ) : (
          <TextInput {...p.nameField} name="name" data-run="name" aria-label={aria(t("register.run.col.name"))} aria-invalid={bad("name")} value={p.d.name} onChange={(e) => p.set("name", e.target.value)} />
        ),
    },
    col(t("register.run.col.birth"), (r) => r.birth || "—", () => (
      <DateInput className="num" label={aria(t("register.run.col.birth"))} aria-invalid={bad("birth")} value={p.d.birth} onDraftChange={(v) => p.set("birth", v)} onChange={(v) => p.set("birth", v)} />
    )),
    col(t("register.run.col.number"), (r) => <span className="num">{r.number}</span>, () => (
      <TextInput className="num" placeholder={t("register.run.numberAuto")} aria-label={aria(t("register.run.col.number"))} value={p.d.number} onChange={(e) => (p.set("number", e.target.value), p.set("numberMode", e.target.value.trim() ? "manual" : "auto"))} />
    )),
    col(t("register.run.col.type"), (r) => (r.type ? label(TYPE, r.type) : "—"), () => (
      <span className={s.cell}>
        <SelectInput aria-label={aria(t("register.run.col.type"))} aria-invalid={bad("type")} value={p.d.type ?? ""} onChange={(e) => p.set("type", (e.target.value || null) as EmploymentType | null)}>
          <option value="">{t("register.run.typePick")}</option>
          {EMPLOYMENT_TYPES.map((v) => <option key={v} value={v}>{label(TYPE, v)}</option>)}
        </SelectInput>
        {tag("type")}
      </span>
    )),
    col(t("register.run.col.place"), (r) => r.place, () => (
      <span className={s.cell}>
        <PathPicker dense options={p.places} value={p.d.unitId} onChange={(v) => p.set("unitId", v)} onUnknown={(text) => p.set("placeTyped", text)} placeholder={t("register.place.unitPlaceholder")} label={aria(t("register.run.col.place"))} openLabel={t("register.place.open")} invalid={Boolean(bad("unit") || bad("where") || bad("workplace"))} />
        {tag("place")}
      </span>
    )),
    col(t("register.run.col.hire"), (r) => <span className="num">{r.hire}</span>, () => (
      <span className={s.cell}>
        <DateInput className="num" label={aria(t("register.run.col.hire"))} aria-invalid={bad("hire")} value={p.hireText} onDraftChange={p.onHire} onChange={p.onHire} onKeyDown={today} />
        {tag("hire")}
        {p.d.type === "CONTRACT" && (
          <Field label={t("register.contractEnd")} required={null}>
            {({ id }) => <DateInput id={id} className="num" min={p.d.hire || undefined} label={aria(t("register.contractEnd"))} aria-invalid={bad("contractEnd")} value={p.d.contractEnd} onDraftChange={(v) => p.set("contractEnd", v)} onChange={(v) => p.set("contractEnd", v)} />}
          </Field>
        )}
      </span>
    ), true),
    col(t("register.run.col.phone"), (r) => <span className="num">{FORMATS.phone.display(r.phone)}</span>, () => (
      <TextInput className="num" inputMode="tel" aria-label={aria(t("register.run.col.phone"))} aria-invalid={bad("phone")} value={FORMATS.phone.display(p.d.phone)} onChange={(e) => p.set("phone", e.target.value.replace(/[^\d]/g, ""))} />
    )),
    col(t("register.run.col.position"), (r) => r.position, () => (
      <span className={s.cell}>
        <TextInput aria-label={aria(t("register.run.col.position"))} aria-invalid={bad("position")} value={p.d.position} onChange={(e) => p.set("position", e.target.value)} />
        {tag("position")}
      </span>
    )),
    col(t("register.run.col.pay"), (r) => <span className="num">{wholeOf(r.pay) === null ? "—" : fmtNumber(wholeOf(r.pay) ?? 0)}</span>, () => (
      <span className={s.cell}>
        <WholeInput aria-label={aria(t("register.run.col.pay"))} aria-invalid={bad("pay")} value={p.d.pay} onValue={(pay) => p.set("pay", pay)} />
        {tag("pay")}
      </span>
    )),
    {
      header: t("register.run.col.act"),
      fit: true,
      cell: (l) =>
        l.kind === "done" ? (
          l.undo === "done" ? <span className={s.n}>{t("register.run.undone")}</span> : p.undoable && l.undo !== "changed" ? <Button size="sm" variant="ghost" aria-disabled={l.undo === "sent" || Boolean(p.undoWhy) || undefined} aria-describedby={p.undoWhy} aria-label={t("register.run.undoOf", { name: l.name })} onClick={() => l.undo !== "sent" && !p.undoWhy && p.onUndo(l)}>{t("register.run.undo")}</Button> : null
        ) : p.onSave ? (
          <Button size="sm" variant="primary" aria-label={t("register.run.save")} onClick={p.onSave}>{t("register.run.submit")} <Kbd keys={modHint("↵")} /></Button>
        ) : null,
    },
  ];
  return (
    <>
      {/* The older rows fold into one line across the table (spec E3-run). */}
      {p.folded > 0 && <p className={s.folded}>{t("register.run.folded", { n: p.folded })} · <Button variant="ghost" onClick={p.onShowAll}>{t("register.run.showAll")}</Button></p>}
      <Table label={t("register.run.title")} rows={lines} columns={columns} rowId={(l) => (l.kind === "done" ? l.id : l.kind)} />
    </>
  );
}
