import { lazy, Suspense, useState } from "react";
import { QueryState } from "../../../lib/react/query-state";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { outcomeUnknown, useCommand } from "../../../lib/react/command";
import { ORG_READS } from "../../../reference/org/api";
import { ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { EmptyState } from "../../../ui/empty-state";
import { Field, TextInput } from "../../../ui/field/field";
import { Card } from "../../../ui/card/card";
import { Banner } from "../../../ui/banner/banner";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import type { BulkRequest } from "../api";
import { appointInChunks, previewInChunks, remainingOf } from "../api/bulk-chunks";
import { DETAIL_READS } from "../api/data-health";
import { decidableEnd, renewBatches, tallyChoices, type RenewBatch, type RenewChoice } from "../domain/renew";
import { ChunksLeft } from "./chunks-left";
import { RenewTable } from "./renew-table";
import { useBulkRows } from "./use-bulk-rows";
import { bulkSelection, useBulkSelection } from "./use-bulk-selection";
import s from "./bulk-page.module.css";

const RenewConsole = lazy(() => chunk(import("./renew-console")).then((m) => ({ default: m.RenewConsole })));

const CHOICES: readonly RenewChoice[] = ["renew", "convert", "leave"];
const request = (b: RenewBatch, memo: string): BulkRequest =>
  b.choice === "renew"
    ? { event_type: "CONTRACT_RENEWAL", employee_ids: b.ids, effective_date: b.effective, contract_end_date: b.end, comment: memo }
    : { event_type: "EMPLOYMENT_TYPE_CHANGE", employee_ids: b.ids, effective_date: b.effective, to_employment_type: "REGULAR", comment: memo };

/**
 * Bulk contract renewal (spec E6-renew, BE-EMP-UI §3): the people picked in the roster, each answered with no default — renew
 * on the same term, convert to open-ended, or not renew (their exit reports open one by one after). The server checks
 * every renewal against the two-year rule first (bulk preview; a refused person is named on their row and nothing is
 * sent); then one batch per answer and contract end, each scheduled for the day after it.
 * The batches go in requests of up to the server's cap, one after another, each all or nothing on its own.
 */
export function RenewPage() {
  return <AccessGate {...operationAccess["POST /api/v1/employees/lifecycle-events/bulk/preview"]}><RenewWorkspace /></AccessGate>;
}

function RenewWorkspace() {
  const picked = useBulkSelection();
  const { rows, q } = useBulkRows({ picked }, null, {}, {});
  const people = rows.flatMap((r) => (r.employee ? [r.employee] : []));
  const [choices, setChoices] = useState<Record<string, RenewChoice>>({});
  const [months, setMonths] = useState<number | null>(null);
  const [memo, setMemo] = useState("");
  const [tried, setTried] = useState(false);
  const [refused, setRefused] = useState<ReadonlyMap<string, string>>(new Map());
  const [done, setDone] = useState<RenewBatch[] | null>(null);
  const keys = useState(() => new Map<string, string>())[0];
  // People whose request went, and where a send in several requests stopped (who is left, and why).
  const [sent, setSent] = useState<ReadonlySet<string>>(new Set());
  const [left, setLeft] = useState<Pick<Awaited<ReturnType<typeof appointInChunks>>, "failed" | "unsent"> & { rest?: BulkRequest[] }>({ failed: null, unsent: [] });
  // A request with no answer is checked before anything else changes: the same people, act and memo replay its key.
  const checking = !!left.failed && outcomeUnknown(left.failed.error);
  const ps = people.map((e) => ({ id: e.id, end: decidableEnd(e) }));
  const n = tallyChoices(ps, choices);
  const batches = renewBatches(ps, choices, months ?? 12);
  const pending = batches.map((b) => ({ ...b, ids: b.ids.filter((id) => !sent.has(id)) })).filter((b) => b.ids.length);
  const run = useCommand({
    run: async (check?: BulkRequest[]) => {
      // Checking a request with no answer sends exactly what was left, as it was sent: rebuilt from the records,
      // which the applied requests may have changed, it would go under new keys.
      const bodies = check ?? pending.map((b) => request(b, memo.trim()));
      // Every renewal is checked first: the server names whoever it would refuse, and nothing is sent. Not when
      // checking: the request may have recorded them, which the preview would now refuse.
      const no = new Map(check ? [] : (await previewInChunks(bodies)).map((r) => [r.employee_id, r.code] as const));
      if (no.size) return { refused: no, out: null, bodies };
      const out = await appointInChunks(bodies, keys);
      // Stopped at the first request: refused, the form stays to fix; unknown with no one after it, the command's own check.
      if (!check && out.sent.length === 0 && out.failed && (!outcomeUnknown(out.failed.error) || out.unsent.length === 0)) throw out.failed.error;
      return { refused: no, out, bodies };
    },
    invalidates: [...DETAIL_READS, ...ORG_READS],
    onSuccess: ({ refused: no, out, bodies }) => {
      setRefused(no);
      if (!out) return;
      const now = new Set([...sent, ...out.sent.map((p) => p.id)]);
      setSent(now);
      setLeft({ ...out, rest: remainingOf(bodies, out) });
      if (now.size) bulkSelection.spend();
      if (now.size) setDone(batches.map((b) => ({ ...b, ids: b.ids.filter((id) => now.has(id)) })).filter((b) => b.ids.length));
    },
  });
  if (q.data === undefined) return <QueryState q={q} layout="form">{() => null}</QueryState>;
  if (picked.size === 0 && !done) return <QueryState q={q} layout="form">{() => <div className="page"><EmptyState title={t("renew.empty.title")} reason={t("renew.empty.reason")} actions={<Link className={buttonClass("primary")} to="/people" search={{}}>{t("people.title")}</Link>} /></div>}</QueryState>;
  const leaving = people.filter((e) => choices[e.id] === "leave");
  const gaps = [n.open > 0 && t("renew.missing.open", { n: n.open }), n.renew > 0 && !months && t("renew.missing.term"), !memo.trim() && t("renew.missing.memo")].filter(Boolean) as string[];
  // While a request has no answer, the one way on is to check it (the same people, act and memo), then send the rest.
  const goOn = () => run.mutate(checking ? left.rest : undefined);
  const submit = () => (setTried(true), !gaps.length && !run.isPending && goOn());
  const steps = [
    { key: "people", label: t("renew.step.people"), state: "done" as const },
    { key: "how", label: t("renew.step.how"), state: n.open ? ("current" as const) : ("done" as const) },
    { key: "check", label: t("renew.step.check"), state: done ? ("done" as const) : n.open ? ("waiting" as const) : ("current" as const) },
    { key: "schedule", label: t("renew.step.schedule"), state: done ? ("current" as const) : ("waiting" as const) },
  ];
  const setAll = (c: RenewChoice) => checking || setChoices((x) => ({ ...Object.fromEntries(people.filter(decidableEnd).map((e) => [e.id, c])), ...x }));
  const kindsBar = (
    <div role="group" aria-label={t("renew.same")} className={s.kinds}>
      <span className={s.steel}>{t("renew.same")}</span>
      {CHOICES.map((c) => <ToggleButton key={c} pressed={false} onClick={() => setAll(c)}>{t(`renew.choice.${c}`)}</ToggleButton>)}
    </div>
  );
  const sideCard = (
    <Card titleId="renew-side" title={t("renew.side.title")}>
      <dl className={s.stats}>{(["renew", "convert", "leave", "open"] as const).map((k) => <div key={k}><dt>{t(`renew.count.${k}`)}</dt><dd className={k === "open" && n.open ? s.err : undefined}>{n[k]}</dd></div>)}</dl>
      <ChoiceField label={t("renew.term")} required options={[{ value: "12", label: t("renew.term.y1") }, { value: "24", label: t("renew.term.y2") }]} value={months ? String(months) : null} onChange={(v) => checking || setMonths(Number(v))} error={tried && n.renew > 0 && !months ? t("renew.missing.term") : undefined} />
      <p className={s.steel}>{t("renew.law")}</p>
      <Field label={t("renew.memo")} required error={tried && !memo.trim() ? t("renew.missing.memo") : undefined}>
        {(p) => <TextInput {...p} maxLength={1000} value={memo} onChange={(e) => checking || setMemo(e.target.value)} />}
      </Field>
    </Card>
  );
  const onChoice = (id: string, c: RenewChoice) => {
    if (checking) return;
    setChoices((x) => ({ ...x, [id]: c }));
    setRefused((m) => (m.has(id) ? new Map([...m].filter(([k]) => k !== id)) : m));
  };
  const refusedBanner = (
    <>
      {refused.size > 0 && <Banner tone="danger" live="assertive">{t("renew.refused", { n: refused.size })}</Banner>}
      <ChunksLeft done={sent.size} failed={left.failed} unsent={left.unsent.length} busy={run.isPending} onResume={goOn} />
    </>
  );

  return (
    <Suspense fallback={<ReadSkeleton layout="form" />}>
      <RenewConsole
        q={q}
        peopleCount={people.length}
        steps={steps}
        notes={kindsBar}
        body={<RenewTable people={people} choices={choices} onChoice={onChoice} refused={refused} months={months ?? 12} tried={tried} mobileLayout="cards" />}
        aside={sideCard}
        refusedBanner={refusedBanner}
        done={done}
        leaving={leaving}
        tried={tried}
        gaps={gaps}
        openCount={n.open}
        pending={run.isPending}
        error={left.failed && !checking ? left.failed.error : run.error}
        renewCount={n.renew}
        convertCount={n.convert}
        onSubmit={submit}
      />
    </Suspense>
  );
}
