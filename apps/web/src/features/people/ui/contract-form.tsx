import { useState } from "react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { CONTRACT_KIND, PAY_UNIT, label } from "../../../lib/labels";
import { announce } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { ContractRefusal } from "./contract-refusal";
import { UnsavedInput } from "./unsaved-input";
import { useDirtyEscape } from "../../../lib/react/dirty-escape";
import { todayKst } from "../../../lib/pure/today";
import { Button, Form } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DateField } from "../../../ui/date/date-field";
import { Field } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { wholeOf } from "../../../ui/number-field/whole-amount";
import { FigureInput, WholeInput } from "../../../ui/number-field/whole-input";
import { useFarAbove } from "../../../ui/number-field/use-far-above";
import { CONTRACT_KINDS, LABOUR, PAY_UNITS, contractIssues, dailyMinutes, draftOf, hasEnd, paidMinutes, weeklyMinutes, workDays, type Contract, type ContractDraft, type ContractKind, type PayUnit } from "../domain/facts";
import { recordContract } from "../api";
import { contractPay } from "../present";
import { DETAIL_READS } from "../api/data-health";

const EMPTY: ContractDraft = { kind: null, start: "", end: "", wage: "", unit: null, hours: "", daily: "", days: "", paid: "" };

/**
 * Records a contract (G1), or a correction of `of`: rows are never edited, a correction is a new row that names the
 * one it replaces and starts from its terms. Required terms follow the kind (LSA art. 17(1): a labour contract states
 * its wage and weekly hours; a fixed-term one its end). Nothing is preselected; errors show on press. With
 * `payClosed` the wage is on record and not this reader's to change: it is neither asked for nor sent, and the
 * server carries it on to a new contract for the same hours.
 */
export function ContractForm({ employeeId, name, of, payClosed = false, onClose, onCorrect }: { employeeId: string; name: string; of?: Contract; payClosed?: boolean; onClose: () => void; onCorrect: (id: string) => void }) {
  const today = todayKst();
  const [d, setD] = useState<ContractDraft>(() => (of ? draftOf(of) : EMPTY));
  const [tried, setTried] = useState(false);
  const set = <K extends keyof ContractDraft>(k: K) => (v: ContractDraft[K]) => setD((x) => ({ ...x, [k]: v }));
  const issues = contractIssues(d, of?.daily_minutes != null, payClosed);
  const error = (k: keyof ContractDraft) => (tried && issues[k] ? t(`facts.contract.error.${issues[k]}`) : undefined);
  const labour = d.kind !== null && LABOUR.includes(d.kind);
  const record = useCommand({
    run: (_: void, key: string) =>
      recordContract(
        employeeId,
        {
          kind: d.kind!,
          start_date: d.start,
          end_date: hasEnd(d.kind) && d.end ? d.end : null,
          ...(payClosed ? {} : { wage_won: wholeOf(d.wage)!, pay_unit: d.unit! }),
          weekly_minutes: weeklyMinutes(d.hours),
          daily_minutes: dailyMinutes(d.daily),
          scheduled_days_per_week: workDays(d.days),
          weekly_paid_minutes: paidMinutes(d.paid),
          supersedes_id: of?.id ?? null,
        },
        key,
      ),
    invalidates: DETAIL_READS,
    onSuccess: onClose,
    announce: () => t(of ? "facts.contract.corrected" : "facts.contract.recorded", { name }),
  });
  const press = () => {
    setTried(true);
    const count = Object.keys(issues).length;
    if (count) return announce(t("facts.errors", { count }));
    record.mutate(undefined);
  };
  const dirty = JSON.stringify(d) !== JSON.stringify(of ? draftOf(of) : EMPTY);
  const { ref, armed } = useDirtyEscape<HTMLDivElement>(dirty, onClose);
  const farAbove = useFarAbove(d.wage, of && d.unit === of.pay_unit ? of.wage_won : null);
  const title = of ? t("facts.contracts.correct.title", { start: fmtDate(of.start_date) }) : t("facts.contracts.record");
  return (
    <div ref={ref}>
      <Form className="form" aria-label={title} noValidate onSubmit={press}>
        <h3 className="panel__title">{title}</h3>
        <ChoiceField
          label={t("facts.contract.kind")}
          required
          options={CONTRACT_KINDS.map((k) => ({ value: k, label: label(CONTRACT_KIND, k) }))}
          value={d.kind}
          onChange={(k) => setD((x) => ({ ...x, kind: k as ContractKind, end: hasEnd(k as ContractKind) ? x.end : "" }))}
          error={error("kind")}
        />
        <DateField label={t("facts.contract.start")} required value={d.start} onChange={set("start")} today={today} error={error("start")} />
        {hasEnd(d.kind) && (
          <DateField
            label={t("facts.contract.end")}
            required={d.kind === "FIXED_TERM"}
            value={d.end}
            onChange={set("end")}
            today={today}
            min={d.start || undefined}

            error={error("end")}
          />
        )}
        {payClosed ? <KeyValue items={[{ key: "wage", label: t("facts.contract.wage"), value: of ? contractPay(of) : t("facts.contract.wage.kept") }]} /> : <>
          <Field label={t("facts.contract.wage")} required unit={t("facts.won")} error={error("wage")} warning={farAbove} hint={!of || farAbove ? undefined : t("uiField.recorded", { value: contractPay(of) })}>
            {(p) => <WholeInput {...p} value={d.wage} onValue={set("wage")} />}
          </Field>
          <ChoiceField label={t("facts.contract.unit")} required options={PAY_UNITS.map((u) => ({ value: u, label: label(PAY_UNIT, u) }))} value={d.unit} onChange={(u) => set("unit")(u as PayUnit)} error={error("unit")} />
        </>}
        <Field label={t("facts.contract.hours")} required={labour} unit={t("facts.contract.hours.unit")}  error={error("hours")}>
          {(p) => <FigureInput {...p} inputMode="decimal" className="num" value={d.hours} onChange={(e) => set("hours")(e.target.value)} />}
        </Field>
        <Field label={t("facts.contract.daily")} required={false} unit={t("facts.contract.hours.unit")} error={error("daily")}>
          {(p) => <FigureInput {...p} inputMode="decimal" className="num" value={d.daily} onChange={(e) => set("daily")(e.target.value)} />}
        </Field>
        <Field label={t("facts.contract.days")} required={false} unit={t("facts.contract.days.unit")} error={error("days")}>
          {(p) => <FigureInput {...p} inputMode="numeric" className="num" value={d.days} onChange={(e) => set("days")(e.target.value)} />}
        </Field>
        <Field label={t("facts.contract.paid")} required={false} unit={t("facts.contract.hours.unit")} error={error("paid")}>
          {(p) => <FigureInput {...p} inputMode="decimal" className="num" value={d.paid} onChange={(e) => set("paid")(e.target.value)} />}
        </Field>
        <UnsavedInput armed={armed} />
        <ContractRefusal error={record.error} onCorrect={onCorrect} />
        <div className="row">
          <Button disabled={record.isPending} onClick={onClose}>{t("common.back")}</Button>
          <Button type="submit" variant="primary" disabled={record.isPending}>{t(of ? "facts.contract.saveCorrection" : "facts.contract.save")}</Button>
        </div>
      </Form>
    </div>
  );
}
