import { Button } from "../../../ui/button/button";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ChipChoice } from "../../../ui/choice/chip-choice";
import { Chip } from "../../../ui/chip";
import { Composer } from "../../../ui/composer/composer";
import { correctEmployee, exitCasesQuery, type Correction, type CorrectionChanges } from "../api";
import { isClosed } from "../domain/exits";
import { FIX_REASONS, correctionField, routeOf, type FixField } from "../domain/fix";
import { ClashChoice } from "./clash-choice";
import { useClash } from "./use-clash";
import { currentOf, draftText, toChange, type Draft } from "./use-fix-draft";
import { FixValue } from "./fix-value";
import type { Card } from "./use-card";
import { Card as Surface } from "../../../ui/card/card";
import s from "./card.module.css";
import { Who } from "./card-who";

const FIELDS: FixField[] = ["name", "sex", "birth_date", "hire_date", "job", "employee_number"];
const EXIT_FIELDS: FixField[] = ["exit_date", "exit_reason"];
const TONE = { now: "ok", second: "info", act: "neutral" } as const;

/**
 * multi-field correction (E4-multi): several fields fixed against one source document, each routed by its own class (applied at
 * once, waiting for a second person, or handed to a personnel action) with one shared reason. Every field keeps its own history row.
 * department is never corrected: its row hands over to the transfer sheet. Someone who left has no department to move from: their
 * last day and reason are corrected here, unless an exit case holds them.
 */
export function FixMulti({ c, onClose, onDone, onAct, onExitCase }: { c: Card; onClose: () => void; onDone: (out: Correction) => void; onAct: (act: string) => void; onExitCase: () => void }) {
  const [v, setV] = useState<Partial<Record<FixField, Draft>>>({});
  const [why, setWhy] = useState<string | null>(null);
  const exited = c.e.status === "EXITED";
  const exits = useQuery({ ...exitCasesQuery({ employeeId: c.e.id }), enabled: exited });
  const cased = exits.data?.items.some((x) => !isClosed(x));
  const fields = exited && !exits.isPending && !cased ? [...FIELDS, ...EXIT_FIELDS] : FIELDS;
  const changes = fields.map((f) => [f, toChange(f, v[f] ?? null, c)] as const).filter(([, x]) => x);
  // In setup, and for a first value, a correction applies at once: no second person.
  const route = (f: FixField) => (routeOf(f) === "second" && (c.setup || currentOf(c, f).first) ? "now" : routeOf(f));
  const counts = { now: changes.filter(([f]) => route(f) === "now").length, second: changes.filter(([f]) => route(f) === "second").length };
  const [opened, setOpened] = useState(c.at);
  const run = useCommand({
    run: (x: { changes: CorrectionChanges; at: string }) => correctEmployee(c.e.id, x.at, x.changes, why ?? undefined),
    invalidates: ["/api/v1/employees", "/api/v1/change-requests"],
    settle: true,
    onSuccess: onDone,
  });
  const clash = useClash(run, changes.map(([f]) => ({ key: correctionField(f), label: t(`empFix.field.${f}`), mine: draftText(f, v[f] ?? null, c), now: currentOf(c, f).text })));
  const missing = !changes.length ? "multi-fields" : !why && !c.setup ? "multi-why" : clash.open ? "multi-clash" : null;
  const press = () => {
    if (missing) return void document.getElementById(missing)?.querySelector<HTMLElement>("input")?.focus();
    const mine = changes.filter(([f]) => !clash.dropped.includes(correctionField(f)));
    if (!mine.length) return onClose();
    // The choice was made between the values on screen, so it goes over those.
    const at = clash.rows.length ? c.at : opened;
    setOpened(at);
    setV({ ...v, ...Object.fromEntries(changes.filter((x) => !mine.includes(x)).map(([f]) => [f, null])) });
    run.mutate({ at, changes: Object.assign({}, ...mine.map(([, x]) => x)) as CorrectionChanges });
  };
  return (
    <Composer
      open
      kicker={<Who c={c} />}
      title={t("empFix.multi.title", { count: changes.length })}
      onClose={onClose}
      pending={run.isPending}
      notice={clash.rows.length ? <ClashChoice id="multi-clash" error={run.error} clash={clash} /> : run.isError && <CommandError error={run.error} />}
      consequence={
        <>
          <span><b>{t("empFix.multi.cons", counts)}</b></span>
          <span className={s.s12}>{t("empFix.multi.rule")}</span>
        </>
      }
      action={{ kind: "profile", mode: "correct", count: 1 }}
      incomplete={Boolean(missing)}
      onSubmit={press}
    >
      <Surface id="multi-fields" look="outline">
        {/* A field being changed says before → after and how it is recorded (E4-multi); the order never moves under typing. */}
        {fields.map((f) => {
          const typed = toChange(f, v[f] ?? null, c);
          return (
            <div key={f} className={s.stackRow}>
              <span className={s.stackHead}>
                <b>{t(`empFix.field.${f}`)}</b>
                {typed && <Chip tone={TONE[route(f)]}>{t(`empFix.multi.route.${route(f)}`)}</Chip>}
                <span className={s.s12}>{t("empFix.multi.now", { value: currentOf(c, f).text })}</span>
              </span>
              {typed && <span className={s.s12}>{t("empFix.multi.change", { from: currentOf(c, f).text, to: draftText(f, v[f] ?? null, c) })}</span>}
              <FixValue c={c} field={f} value={v[f] ?? null} onChange={(x) => setV({ ...v, [f]: x })} />
            </div>
          );
        })}
        {(!exited || cased) && <div className={s.stackRow}>
          <span className={s.stackHead}><b>{t(exited ? "empFix.field.exit_date" : "empCard.f.unit")}</b>{!exited && <Chip>{t("empFix.multi.route.act")}</Chip>}<span className={s.s12}>{t(exited ? "empFix.multi.exitCase" : "empFix.multi.unit")}</span></span>
          <Button variant="ghost" onClick={exited ? onExitCase : () => onAct("TRANSFER")}>{t(exited ? "person.exit.open" : "empFix.multi.toTransfer")}</Button>
        </div>}
      </Surface>
      {!c.setup && <div id="multi-why"><ChipChoice label={t("empFix.multi.why")} options={FIX_REASONS.map((r) => ({ value: r, label: t(`empFix.reason.${r}`) }))} value={why} onChange={setWhy} /></div>}
    </Composer>
  );
}
