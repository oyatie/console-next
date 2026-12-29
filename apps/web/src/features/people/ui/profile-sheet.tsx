import { useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtKrw } from "@console/i18n/format";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { FORMATS, phoneE164 } from "../../../lib/pure/formats";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DateField } from "../../../ui/date/date-field";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { MaskedField } from "../../../ui/masked-field/masked-field";
import { correctEmployee, fileRequest, type ChangeRequest, type Correction, type CorrectionChanges } from "../api";
import { changes, EMPTY, secondPersonFields, type Current, type Draft, type Field as Key } from "../domain/corrections";
import { Composer } from "../../../ui/composer/composer";
import { KeyValue } from "../../../ui/key-value/key-value";
import { wholeProblem } from "../../../ui/number-field/whole-amount";
import { useFarAbove } from "../../../ui/number-field/use-far-above";
import { WholeInput } from "../../../ui/number-field/whole-input";
import { ClashChoice } from "./clash-choice";
import { useClash } from "./use-clash";
import s from "./lifecycle.module.css";

type Detail = components["schemas"]["EmployeeDetail"];
const REASON_MAX = 100;
const NOTE_MAX = 1000;

export type ProfileDone = { kind: "corrected"; out: Correction } | { kind: "requested"; out: ChangeRequest };

/**
 * Corrects (BW-18) or asks HR to correct (BW-17) an employee's master data: each field shows the
 * record's value and takes only a new one; nothing changes until typed. HR corrects against the version it read;
 * a branch reader files the same changes as a request, or anything else as a written request.
 * the reason is free text up to 100 characters because the server has no reason-code domain for requests
 * and corrections yet (backend ask); it becomes the code field once one is registered.
 */
export function ProfileSheet({ d, mode, onClose, onDone }: { d: Detail; mode: "correct" | "request"; onClose: () => void; onDone: (done: ProfileDone) => void }) {
  const e = d.employee;
  const m = d.employment ?? d.pending_employment;
  const [v, setV] = useState<Draft>(EMPTY);
  const [kind, setKind] = useState<"PROFILE_CORRECTION" | "OTHER" | null>(mode === "correct" ? "PROFILE_CORRECTION" : null);
  const [reason, setReason] = useState("");
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const current: Current = { name: e.name, phone: (m?.phone_e164 ?? d.phone_e164) ?? undefined, hire_date: e.hire_date ?? undefined, employment_type: m?.employment_type ?? undefined, base_pay: m?.base_pay != null ? String(m.base_pay) : undefined };
  // A branch reader is not shown phone or pay, a reader without the payroll right no pay (the server omits them): said, not shown as empty.
  const hidden = (k: Key) => m?.base_pay === undefined && Boolean(m) && (k === "base_pay" || (k === "phone" && !m?.pay_withheld));
  // The first employment type makes the employment record a pay is kept on; a pay typed into a box that is gone counts for nothing.
  const payShown = kind === "PROFILE_CORRECTION" && Boolean(m || v.employment_type) && !hidden("base_pay");
  const shown = payShown ? v : { ...v, base_pay: "" };
  const diff = changes(current, shown);
  const second = secondPersonFields(diff, current);
  const other = mode === "request" && kind === "OTHER";
  const pay = wholeProblem(shown.base_pay);
  const phone = Boolean(kind === "PROFILE_CORRECTION" && diff.phone && !phoneE164(diff.phone));
  const missing = { kind: !kind, pay: pay !== undefined, phone, fields: kind === "PROFILE_CORRECTION" && Object.keys(diff).length === 0 && !pay, reason: !reason.trim(), note: other && !note.trim() };
  const count = Object.values(missing).filter(Boolean).length;
  const [opened, setOpened] = useState(e.updated_at);
  const run = useCommand({
    run: async (x: { changes: CorrectionChanges; at: string }): Promise<ProfileDone> =>
      mode === "correct"
        ? { kind: "corrected", out: await correctEmployee(e.id, x.at, x.changes, reason.trim(), note.trim()) }
        : { kind: "requested", out: await fileRequest({ kind: kind!, employeeId: e.id, changes: other ? undefined : x.changes, reason: reason.trim(), note: note.trim() }) },
    invalidates: ["/api/v1/employees", "/api/v1/change-requests"],
    onSuccess: onDone,
  });
  const set = (patch: Partial<Draft>) => {
    run.reset();
    setV((x) => ({ ...x, ...patch }));
  };
  // The phone arrives as the server's mask, shown as is.
  const said = (k: Key, c: string) => k === "hire_date" ? fmtDate(c) : k === "employment_type" ? label(EMPLOYMENT_TYPE, c) : k === "base_pay" ? fmtKrw(c) : c;
  const was = (k: Key) => {
    const c = current[k];
    if (hidden(k)) return t("people.field.restricted");
    return c ? said(k, c) : t("person.field.notSet");
  };
  const typed = Object.entries(diff) as [Key, string][];
  const clash = useClash(run, typed.map(([k, x]) => ({ key: k, label: t(`profile.field.${k}`), mine: k === "phone" ? shown.phone : said(k, x), now: was(k) })));
  const farAbove = useFarAbove(v.base_pay, current.base_pay);
  const hint = (k: Key) => t("profile.current", { value: was(k) });
  const consequence =
    mode === "request" ? t("profile.request.consequence", { name: e.name })
    : second.length ? t("profile.correct.consequence.second", { name: e.name })
    : t("profile.correct.consequence", { name: e.name });
  return (
    <Composer
      title={t(mode === "correct" ? "profile.correct.title" : "profile.request.title", { name: e.name })}
      subtitle={[e.employee_number, e.org_unit, e.position].filter(Boolean).join(" · ")}
      onClose={onClose}
      pending={run.isPending}
      notice={clash.rows.length ? <ClashChoice id="pf-clash" error={run.error} clash={clash} /> : run.isError && <CommandError error={run.error} />}
      consequence={<span>{consequence}</span>}
      action={{ kind: "profile", mode: mode === "correct" ? "correct" : "request", count: 1 }}
      tone={"primary"}
      missing={tried ? count : 0}
      onSubmit={() => {
        setTried(true);
        if (count > 0) return false;
        if (clash.open) return void document.getElementById("pf-clash")?.querySelector<HTMLElement>("input")?.focus();
        const mine = typed.filter(([k]) => !clash.dropped.includes(k));
        if (kind === "PROFILE_CORRECTION" && !mine.length) return onClose();
        // The choice was made between the values on screen, so it goes over those.
        const at = clash.rows.length ? e.updated_at : opened;
        setOpened(at);
        setV({ ...v, ...Object.fromEntries(clash.dropped.map((k) => [k, ""])) });
        run.mutate({ at, changes: Object.fromEntries(mine) as CorrectionChanges });
      }}
    >
      {mode === "request" && (
        <ChoiceField
          label={t("profile.request.kind")}
          required
          options={[
            { value: "PROFILE_CORRECTION", label: t("profile.request.kind.PROFILE_CORRECTION"), description: t("profile.request.kind.PROFILE_CORRECTION.note") },
            { value: "OTHER", label: t("profile.request.kind.OTHER"), description: t("profile.request.kind.OTHER.note") },
          ]}
          value={kind}
          onChange={(k) => (run.reset(), setKind(k as typeof kind))}
          error={tried && missing.kind ? t("profile.request.kind.missing") : undefined}
        />
      )}
      {kind === "PROFILE_CORRECTION" && (
        <section className={s.section} aria-labelledby="pf-what">
          <h3 id="pf-what" className="sr-only">{t("profile.section.what")}</h3>
          {tried && missing.fields && <p className={s.error} role="alert">{t("profile.fields.missing")}</p>}
          <Field label={t("profile.field.name")} required={false} hint={hint("name")}>
            {(p) => <TextInput {...p} value={v.name} maxLength={100} onChange={(x) => set({ name: x.target.value })} />}
          </Field>
          <DateField label={t("profile.field.hire_date")} required={false} value={v.hire_date} onChange={(hire_date) => set({ hire_date })} today={todayKst()} max={todayKst()} basis={hint("hire_date")} />
          {/* A field the requester may not read is not offered (no pay change proposed unseen). HR
              corrects a phone kept on the person too, when there is no employment profile. */}
          {(m || mode === "correct") && !hidden("phone") && <MaskedField label={t("profile.field.phone")} required={false} format={FORMATS.phone} value={v.phone} onChange={(phone) => set({ phone })} hint={hint("phone")} error={tried && phone ? t("register.err.phone") : undefined} />}
          <ChoiceField
            label={t("profile.field.employment_type")}
            required={false}
            hint={hint("employment_type")}
            options={EMPLOYMENT_TYPE.values.filter((x) => x !== current.employment_type).map((x) => ({ value: x, label: label(EMPLOYMENT_TYPE, x) }))}
            value={v.employment_type || null}
            onChange={(employment_type) => set({ employment_type })}
            footer={v.employment_type && <Button variant="ghost" onClick={() => set({ employment_type: "" })}>{t("profile.clear")}</Button>}
          />
          {payShown && (
          <Field label={t("profile.field.base_pay")} required={false} unit={t("profile.won")} hint={farAbove ? undefined : hint("base_pay")} error={tried ? pay : undefined} warning={farAbove}>
            {(p) => <WholeInput {...p} value={v.base_pay} onValue={(base_pay) => set({ base_pay })} />}
          </Field>
          )}
          {m?.pay_withheld && <KeyValue items={[{ key: "base_pay", label: t("profile.field.base_pay"), value: t("facts.pay.withheld") }]} />}
          {mode === "correct" && second.length > 0 && <p className={s.note}>{t("profile.correct.secondNote", { fields: second.map((f) => t(`profile.field.${f}`)).join(", ") })}</p>}
        </section>
      )}
      <section className={s.section} aria-labelledby="pf-why">
        <h3 id="pf-why" className="sr-only">{t("lifecycle.section.why")}</h3>
        <Field label={t("profile.reason")} required hint={t("lifecycle.reason.count", { count: reason.length, max: REASON_MAX })} error={tried && missing.reason ? t("lifecycle.reason.missing") : undefined}>
          {(p) => <TextInput {...p} value={reason} maxLength={REASON_MAX} onChange={(x) => (run.reset(), setReason(x.target.value))} />}
        </Field>
        <Field label={t("profile.note")} required={other} hint={t("lifecycle.reason.count", { count: note.length, max: NOTE_MAX })} error={tried && missing.note ? t("profile.note.missing") : undefined}>
          {(p) => <TextArea {...p} value={note} maxLength={NOTE_MAX} onChange={(x) => (run.reset(), setNote(x.target.value))} />}
        </Field>
      </section>
    </Composer>
  );
}
