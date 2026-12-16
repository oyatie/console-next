// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { Link, useRouterState } from "@tanstack/react-router";
import type { Checklist } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { useCommand, useOwnWrite } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import type { ReadState } from "../../../lib/react/query-view";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { mediaQueries } from "../../../ui/breakpoints";
import { Worklist } from "../../../ui/patterns/worklist";
import { Table, type Column } from "../../../ui/table";
import { currentStep } from "../../../ui/setup-rail/current-step";
import { SetupProgress, SetupStateCell, SetupStepBody, SetupStepFooter, setupStepsTable } from "../../../ui/setup-rail/setup-board";
import { SETUP_READS, skipStep } from "../api";
import { finished } from "../domain/rail";
import { onboardingError } from "../present";
import { SheetDownload } from "./setup-bulk";
import { StartOver } from "./start-over";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { useStepParts, type StepParts } from "./setup-steps";

// The pane stands in for the steps where the pane grid stacks (a phone), and sits beside them everywhere else.
const onPhoneChange = (change: () => void) => {
  if (typeof matchMedia !== "function") return () => {};
  const m = matchMedia(mediaQueries.phone);
  m.addEventListener("change", change);
  return () => m.removeEventListener("change", change);
};
const isPhone = () => typeof matchMedia === "function" && matchMedia(mediaQueries.phone).matches;

/** What Home hands the setup arrangement: its read, its heading, and any inbox rows that are not setup steps. */
type SetupSlots = { q: ReadState; title: ReactNode; titleId: string; rows?: ReactNode };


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
  // Below the wide desk the pane would squeeze the steps (a phone shows it in their place), so there the steps come
  // first and a step opens when picked.
  // The pane opens on the first unfinished step this viewer can do: a delegated viewer starts on their own work.
  const [open, setOpen] = useState<string | null>(() => typeof matchMedia === "function" && matchMedia(mediaQueries["below-wide"]).matches ? null
    : currentStep(c.steps.filter((x) => x.can_act)) ?? held ?? c.steps[0]?.key ?? null);
  const skip = useCommand({ run: skipStep, invalidates: SETUP_READS, settle: true });
  // The open step moves on with the viewer: a checklist that lands while this tab writes, or just after, answers their
  // own act (a skip, a passkey, a form saved on another screen), and a navigation that lands on Home starts afresh. The
  // pane follows only if it showed the held step or one now finished, to the first unfinished step the viewer can do.
  // Any other checklist is a colleague's change, and moves nothing.
  const ownWrite = useOwnWrite();
  const visit = useRouterState({ select: (r) => r.location.state["__TSR_key"] });
  const [seen, setSeen] = useState({ c, visit });
  if (seen.c !== c || seen.visit !== visit) {
    setSeen({ c, visit });
    const visited = seen.visit !== visit;
    if (visited || ownWrite()) {
      const next = currentStep(c.steps);
      const mine = currentStep(c.steps.filter((x) => x.can_act)) ?? next;
      const shown = c.steps.find((x) => x.key === open);
      setHeld(next);
      if (mine && open !== null && (visited || open === held || !shown || finished(shown))) setOpen(mine);
    }
  }
  const surface = useRef<HTMLDivElement>(null);
  const picked = parts.find((p) => p.step.key === open);
  // A step's one action is in its row; the pane repeats it only on a phone, where it is shown in place of the rows.
  const phone = useSyncExternalStore(onPhoneChange, isPhone, () => false);
  const primary = phone ? picked?.action({ primary: true, sm: false }) : undefined;
  const done = c.steps.filter(finished).length;
  const left = c.steps.filter((x) => !finished(x));
  const progress = t("uiSetupRail.progress", { done, total: c.steps.length });
  const rowOf = (key: string) => surface.current?.querySelector<HTMLElement>(`tr[data-id="${CSS.escape(key)}"]`);
  const focusPane = () => surface.current?.closest("[data-pane-grid]")?.querySelector<HTMLElement>('aside[data-pane="record"] h2[tabindex]')?.focus();
  const counts = c.steps[0]?.counts;
  const orgAllowed = c.steps.some((x) => x.key === "org" && x.can_act);
  const startOver = useReleaseToggle("setup-start-over");
  const columns: Column<StepParts>[] = [
    // A phone card keeps the state, the step, its one action and, under them, the details.
    { header: t("uiSetupRail.col.order"), card: "omit", cell: (p) => <span className="num">{p.n}</span> },
    { header: t("uiSetupRail.col.group"), card: "omit", cell: (p) => p.group },
    { header: t("uiSetupRail.col.step"), card: "fact", cell: (p) => <strong>{p.title}</strong> },
    { header: t("uiSetupRail.col.state"), card: "status", cell: (p) => <SetupStateCell state={p.step.state} label={t(`uiSetupRail.state.${p.step.state}`)} /> },
    { header: t("uiSetupRail.col.detail"), card: "title", cell: (p) => p.status },
    // Who does each step stays at every desk width: it is why a row has no action. A phone leaves it to the pane.
    { header: t("uiSetupRail.col.owner"), card: "omit", cell: (p) => <span data-step-owner>{p.owner}</span> },
    { header: t("home.worklist.col.action"), card: "action", cell: (p) => p.action({ primary: p.step.key === held, sm: true }) },
  ];
  return (
    <Worklist
      q={q}
      // The history link ends the head, so the sheet button coming or going never moves it.
      head={{ title, titleId, actions: orgAllowed && <>
        <SheetDownload />
        <Link to="/org/history" className={buttonClass("ghost", { size: "sm" })}>{t("setup.bulk.history")}</Link>
      </> }}
      list={
        <div ref={surface}>
          <section aria-labelledby={headingId}>
            <SetupProgress id={headingId} title={t("setup.title")} done={done} total={c.steps.length} progress={progress}
              jumps={parts.map((p) => ({ key: p.step.key, n: p.n, title: p.title, state: p.step.state, held: p.step.key === held, open: p.step.key === open,
                label: t("uiSetupRail.progress.step", { n: p.n, step: p.title, state: t(`uiSetupRail.state.${p.step.state}`) }) }))}
              onJump={(key) => { setOpen(key); rowOf(key)?.focus(); }}
              figures={counts && [
                { key: "entities", label: t("setup.golive.details.legal_entity"), value: fmtNumber(counts.entities) },
                { key: "workplaces", label: t("setup.golive.details.workplace"), value: fmtNumber(counts.workplaces) },
                { key: "units", label: t("setup.golive.details.units"), value: fmtNumber(counts.units) },
                { key: "people", label: t("setup.stats.people"), value: fmtNumber(counts.people) },
              ]} />
            <Table label={t("setup.title")} density="compact" mobileLayout="compact" tableClassName={setupStepsTable} rows={parts} rowId={(p) => p.step.key} columns={columns}
              selected={open ?? undefined} onSelect={setOpen} onOpen={focusPane}
              rowAttrs={(p) => ({ "data-step": "", "data-state": p.step.state, "data-locked": p.step.can_act ? undefined : "", "aria-current": p.step.key === held ? "step" : undefined })} />
          </section>
          {rows}
          {contact}
          {orgAllowed && startOver && <StartOver />}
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
        // The footer holds the step's skip and, on a phone, its action; a step with neither has none.
        footer: (picked.skip || primary) ? <SetupStepFooter error={<CommandError error={skip.error} own={onboardingError} />}>
          {picked.skip && <Button disabled={skip.isPending} onClick={() => skip.mutate(picked.skip!)}>{t(`setup.skip.${picked.skip}`)}</Button>}
          {primary}
        </SetupStepFooter> : undefined,
        children: <SetupStepBody waysLabel={t("setup.pane.bulk")} ways={picked.bulk} notes={picked.notes} list={picked.blockers} facts={[
          { key: "state", label: t("uiSetupRail.col.state"), value: picked.waiting ?? t(`uiSetupRail.state.${picked.step.state}`) },
          { key: "status", label: t("uiSetupRail.col.detail"), value: picked.status && picked.status !== picked.waiting ? picked.status : "—" },
          ...(picked.why ? [{ key: "why", label: t("uiSetupRail.fact.why"), value: picked.why }] : []),
          { key: "owner", label: t("uiSetupRail.col.owner"), value: picked.ownerFact },
        ]} />,
      } : null}
      statusSegments={[
        { id: "progress", content: `${t("setup.title")} ${progress}` },
        ...(picked ? [{ id: "selected", tone: "strong" as const, content: t("uiSetupRail.status.selected", { n: picked.n, step: picked.title }) }] : []),
        { id: "remaining", content: t("uiSetupRail.status.remaining", { count: left.length, locked: left.filter((x) => !x.can_act).length }) },
      ]}
    />
  );
}
