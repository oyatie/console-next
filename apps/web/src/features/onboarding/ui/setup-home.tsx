// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useRef, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { AlertTriangle, Ban, Check, Circle } from "lucide-react";
import type { Checklist } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { useCommand, useOwnWrite } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import type { ReadState } from "../../../lib/react/query-view";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { KeyValue, StatRow } from "../../../ui/key-value/key-value";
import { mediaQueries } from "../../../ui/breakpoints";
import { Worklist } from "../../../ui/patterns/worklist";
import { Table, type Column } from "../../../ui/table";
import { currentStep } from "../../../ui/setup-rail/current-step";
import { SETUP_READS, skipStep } from "../api";
import { onboardingError } from "../present";
import { SheetDownload } from "./setup-bulk";
import { useStepParts, type StepParts } from "./setup-steps";
import s from "./setup-home.module.css";

/** What Home hands the setup arrangement: its read, its heading, and any inbox rows that are not setup steps. */
type SetupSlots = { q: ReadState; title: ReactNode; titleId: string; rows?: ReactNode };

const finished = (x: { state: string }) => x.state === "done" || x.state === "attention";
const STATE_ICON = { todo: Circle, done: Check, attention: AlertTriangle, blocked: Ban } as const;
function StateIcon({ state }: { state: StepParts["step"]["state"] }) {
  const Icon = STATE_ICON[state as keyof typeof STATE_ICON] ?? Circle;
  return <Icon size={12} strokeWidth={state === "done" ? 3 : 2} aria-hidden />;
}
function StateCell({ state }: { state: StepParts["step"]["state"] }) {
  return <span className={s.state} data-step-state={state}><StateIcon state={state} />{t(`uiSetupRail.state.${state}`)}</span>;
}

/**
 * Home before go-live (worklist pattern): the steps in the server's order as one table, each with its one action where
 * the work is done, and the open step's pane. The open step is the viewer's: the first unfinished step when Home opens,
 * or the one they pick. A colleague's change re-draws cells in place and never moves it; the viewer's own skip, or
 * coming back to Home, moves it on. `formDownload` is the import's form, handed in by the route.
 */
export function SetupHome({ c, q, title, titleId, rows, formDownload }: SetupSlots & { c: Checklist; formDownload?: ReactNode }) {
  const headingId = useId();
  const { parts, contact } = useStepParts(c, formDownload);
  const [held, setHeld] = useState(() => currentStep(c.steps));
  // A phone shows the pane in place of the list, so there the steps come first and a step opens when picked.
  const [open, setOpen] = useState<string | null>(() => typeof matchMedia === "function" && matchMedia(mediaQueries.phone).matches ? null : held ?? c.steps[0]?.key ?? null);
  const skip = useCommand({ run: skipStep, invalidates: SETUP_READS, settle: true });
  // A checklist that lands while this tab writes, or just after, answers the viewer's own act (a skip, a passkey, a
  // form saved on another screen): it moves the open step on. Any other is a colleague's, and moves nothing.
  const ownWrite = useOwnWrite();
  const [seen, setSeen] = useState(c);
  if (seen !== c) {
    setSeen(c);
    if (ownWrite()) {
      const next = currentStep(c.steps);
      setHeld(next);
      if (next && open !== null) setOpen(next);
    }
  }
  const surface = useRef<HTMLDivElement>(null);
  const picked = parts.find((p) => p.step.key === open);
  const done = c.steps.filter(finished).length;
  const left = c.steps.filter((x) => !finished(x));
  const progress = t("uiSetupRail.progress", { done, total: c.steps.length });
  const rowOf = (key: string) => surface.current?.querySelector<HTMLElement>(`tr[data-id="${CSS.escape(key)}"]`);
  const focusPane = () => surface.current?.closest("[data-pane-grid]")?.querySelector<HTMLElement>('aside[data-pane="record"] h2[tabindex]')?.focus();
  const counts = c.steps[0]?.counts;
  const orgAllowed = c.steps.some((x) => x.key === "org" && x.can_act);
  const columns: Column<StepParts>[] = [
    // A phone card keeps the state, the step, its one action and, under them, the details.
    { header: t("setup.col.order"), card: "omit", cell: (p) => <span className="num">{p.n}</span> },
    { header: t("setup.col.group"), card: "omit", cell: (p) => p.group },
    { header: t("setup.col.step"), card: "fact", cell: (p) => <strong>{p.title}</strong> },
    { header: t("setup.col.state"), card: "status", cell: (p) => <StateCell state={p.step.state} /> },
    { header: t("setup.col.detail"), card: "title", cell: (p) => p.status },
    { header: t("setup.col.owner"), wide: true, cell: (p) => <span data-step-owner>{p.owner}</span> },
    { header: t("home.worklist.col.action"), card: "action", cell: (p) => p.action({ primary: p.step.key === held, sm: true }) },
  ];
  return (
    <Worklist
      q={q}
      head={{ title, titleId, actions: orgAllowed && <>
        <Link to="/org/history" className={buttonClass("ghost", { size: "sm" })}>{t("setup.bulk.history")}</Link>
        <SheetDownload />
      </> }}
      list={
        <div ref={surface}>
          <section className={s.setup} aria-labelledby={headingId}>
            <div className={s.band}>
              <div className={s.progress}>
                <h2 id={headingId} className={s.title}>{t("setup.title")}</h2>
                <span className={s.count} role="progressbar" aria-labelledby={headingId} aria-valuemin={0} aria-valuenow={done} aria-valuemax={c.steps.length} aria-valuetext={progress}>{progress}</span>
                <ol className={s.chips}>
                  {parts.map((p) => (
                    <li key={p.step.key}>
                      <ToggleButton size="sm" className={s.chip} data-state={p.step.state} data-held={p.step.key === held || undefined} pressed={p.step.key === open}
                        aria-label={t("setup.progress.step", { n: p.n, step: p.title, state: t(`uiSetupRail.state.${p.step.state}`) })}
                        onClick={() => { setOpen(p.step.key); rowOf(p.step.key)?.focus(); }}>
                        {/* Every state draws one icon of one size, so a step changing state never moves the jumps after it. */}
                        <StateIcon state={p.step.state} />
                        <span aria-hidden>{p.n}{p.step.key === held ? ` ${p.title}` : ""}</span>
                      </ToggleButton>
                    </li>
                  ))}
                </ol>
              </div>
              {counts && <StatRow items={[
                { key: "entities", label: t("setup.golive.details.legal_entity"), value: fmtNumber(counts.entities) },
                { key: "workplaces", label: t("setup.golive.details.workplace"), value: fmtNumber(counts.workplaces) },
                { key: "units", label: t("setup.golive.details.units"), value: fmtNumber(counts.units) },
                { key: "people", label: t("setup.stats.people"), value: fmtNumber(counts.people) },
              ]} />}
            </div>
            <Table label={t("setup.title")} density="compact" mobileLayout="compact" tableClassName={s.steps} rows={parts} rowId={(p) => p.step.key} columns={columns}
              selected={open ?? undefined} onSelect={setOpen} onOpen={focusPane}
              rowAttrs={(p) => ({ "data-step": "", "data-state": p.step.state, "data-locked": p.step.can_act ? undefined : "", "aria-current": p.step.key === held ? "step" : undefined })} />
          </section>
          <CommandError error={skip.error} own={onboardingError} />
          {rows}
          {contact}
        </div>
      }
      onSelect={setOpen}
      onOpen={focusPane}
      record={picked ? {
        id: picked.step.key,
        label: t("setup.pane.label"),
        title: picked.title,
        meta: t("setup.pane.meta", { n: picked.n, total: c.steps.length, group: picked.group }),
        onClose: () => setOpen(null),
        returnFocus: () => rowOf(picked.step.key),
        footer: <div className={s.footer}>
          {picked.skip && <Button disabled={skip.isPending} onClick={() => skip.mutate(picked.skip!)}>{t(`setup.skip.${picked.skip}`)}</Button>}
          {picked.action({ primary: true, sm: false })}
        </div>,
        // The other ways come first and every fact keeps its row, so a colleague's change re-draws text under them.
        children: <div className={s.pane}>
          {picked.bulk.length > 0 && <section aria-label={t("setup.pane.bulk")} className={s.bulk}>
            <h3 className={s.subhead}>{t("setup.pane.bulk")}</h3>
            <div className="row wrap">{picked.bulk}</div>
          </section>}
          <KeyValue items={[
            { key: "state", label: t("setup.col.state"), value: picked.waiting ?? t(`uiSetupRail.state.${picked.step.state}`) },
            { key: "status", label: t("setup.col.detail"), value: picked.status && picked.status !== picked.waiting ? picked.status : "—" },
            ...(picked.why ? [{ key: "why", label: t("setup.fact.why"), value: picked.why }] : []),
            { key: "owner", label: t("setup.col.owner"), value: picked.owner },
          ]} />
          {picked.notes.map((n) => <p key={n} className="muted">{n}</p>)}
          {picked.blockers}
        </div>,
      } : null}
      statusSegments={[
        { id: "progress", content: `${t("setup.title")} ${progress}` },
        ...(picked ? [{ id: "selected", tone: "strong" as const, content: t("setup.status.selected", { n: picked.n, step: picked.title }) }] : []),
        { id: "remaining", content: t("setup.status.remaining", { count: left.length, locked: left.filter((x) => !x.can_act).length }) },
      ]}
    />
  );
}
