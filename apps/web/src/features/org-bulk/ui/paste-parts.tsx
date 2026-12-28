// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { OrgStructureNodeServed as Node } from "@console/api/pending";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { checklistRef, entitiesRef as entitiesQuery } from "../../../reference/entity/api";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { TextArea } from "../../../ui/field/text-area";
import { Receipt } from "../../../ui/receipt/receipt";
import { BATCH_READS, commitBatches, type Committed } from "../api";
import { deptWrites, emptyAnswers, entityOps, openQuestions, orgOps, ready, wpRef, type SiteAnswers } from "../domain/ops";
import { parseOutline } from "../domain/outline";
import { planCounts, planOutline, type PlanRoot, type PlanRow } from "../domain/plan";
import { CommitError } from "./commit-error";
import { CommittedReceipt } from "./committed";
import { PlanList } from "./plan-list";
import { SiteCard } from "./site-card";
import s from "./bulk.module.css";

export function findRoot(ents: Node[], entity?: string, workplace?: string): { root: PlanRoot; owner: Node } | undefined {
  for (const e of ents) {
    if (e.id === entity) return { root: { kind: "entity", node: e }, owner: e };
    const w = workplace ? e.children.find((c) => c.id === workplace) : undefined;
    if (w) return { root: { kind: "workplace", node: w }, owner: e };
  }
  return undefined;
}

/** What a commit recorded, by the plan that was sent. */
const doneText = (sent: PlanRow[]) => {
  const { workplaces, depts } = planCounts(sent);
  return t("orgBulk.done", { workplaces, depts });
};

export function usePasteEditor({ root, entity }: { root: PlanRoot; entity: Node }) {
  const [text, setText] = useState("");
  const [names, setNames] = useState<Record<number, string>>({});
  const [answers, setAnswers] = useState<Record<string, SiteAnswers>>({});
  const [done, setDone] = useState<{ c: Committed; message: string } | null>(null);
  const memo = useRef<{ entity?: Committed }>({});
  const entities = useQuery(entitiesQuery);
  const corp = entities.data?.items.find((e) => e.id === entity.id)?.biz_kind === "CORPORATION";
  const { rows: outline, shape } = useMemo(() => parseOutline(text), [text]);
  const plan = useMemo(() => planOutline(root, outline, names), [root, outline, names]);
  const counts = planCounts(plan);
  // In setup a new workplace's answers are optional: it goes with what was answered, and the rest is completed on its record.
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  const newSites = plan.filter((r) => r.level === "workplace" && r.status === "create");
  const open = newSites.reduce((n, r) => n + openQuestions(answers[wpRef(r.at)] ?? emptyAnswers(), setup), 0);
  const mains = entity.children.filter((w) => w.kind === "WORKPLACE").map((w) => ({ id: w.id, name: w.name }));
  const commit = useCommand({
    run: (sent: PlanRow[], key: string) => commitBatches(key, entityOps(root, sent, answers, corp, "", setup), (ids) => orgOps(root, sent, ids), memo.current),
    invalidates: BATCH_READS,
    announce: (_, sent) => doneText(sent),
    onSuccess: (c, sent) => setDone({ c, message: doneText(sent) }),
  });
  const restart = () => {
    setText(""); setNames({}); setAnswers({}); setDone(null); memo.current = {};
  };
  const can = entities.isSuccess && ready(plan, answers, "", setup) && !commit.isPending;
  const foot =
    plan.length === 0 ? t("orgBulk.foot.empty")
    : counts.fix || open ? t("orgBulk.foot.blocked", { fix: counts.fix, open })
    : counts.workplaces + counts.depts === 0 ? t("orgBulk.foot.nothing")
    : t("orgBulk.foot.ready", { workplaces: counts.workplaces, depts: counts.depts });

  const receiptView = done ? (
    <CommittedReceipt committed={done.c} message={done.message} again={restart} />
  ) : null;

  const inputSection = (
    <section className={s.col}>
      <h2 className={s.colHead}>
        <label htmlFor="paste-text">{t("orgBulk.paste.input")}</label>
        <span className={s.legend}>{t("orgBulk.paste.lines", { count: outline.length })}</span>
      </h2>
      <TextArea id="paste-text" className={s.paste} value={text} placeholder={t("orgBulk.paste.placeholder")} onChange={(e) => setText(e.target.value)} spellCheck={false} />
      {outline.length > 0 && <p className={s.note} role="status">{t("orgBulk.paste.shape", { by: shape.by, depth: shape.depth, kind: plan.some((r) => r.level === "workplace" && r.kind) ? "yes" : "no" })}</p>}
    </section>
  );

  const planSection = (
    <section className={s.col} aria-labelledby="plan-title">
      <h2 id="plan-title" className={s.colHead}>
        {t("orgBulk.plan.title")}
        <span className={s.legend}>
          <span>{t("orgBulk.plan.count.create", { count: counts.workplaces + counts.depts })}</span>
          <span>{t("orgBulk.plan.count.link", { count: counts.links })}</span>
          {counts.fix > 0 && <span>{t("orgBulk.plan.count.fix", { count: counts.fix })}</span>}
        </span>
      </h2>
      {plan.length ? (
        <PlanList rows={plan} names={names} onRename={(at, n) => setNames((x) => ({ ...x, [at]: n }))} rootName={root.node.name} levelOffset={root.kind === "workplace" ? 1 : 0} />
      ) : (
        <p className={s.note}>{t("orgBulk.plan.empty")}</p>
      )}
    </section>
  );

  const railSection = (flat = false) => (
    <aside className={s.rail}>
      {newSites.map((r) => (
        <SiteCard key={r.at} name={r.name} value={answers[wpRef(r.at)] ?? emptyAnswers()} onChange={(v) => setAnswers((x) => ({ ...x, [wpRef(r.at)]: v }))} mains={mains} setup={setup} />
      ))}
      <section className={flat ? s.card : `card ${s.card}`}>
        <h2 className={s.cardHead}>{t("orgBulk.summary.title")}</h2>
        <p className={s.note}>{t("orgBulk.summary.what", { workplaces: counts.workplaces, depts: counts.depts, links: counts.links })}</p>
        <p className={s.note}>{t("orgBulk.summary.setup", { total: counts.workplaces + counts.depts })}</p>
      </section>
    </aside>
  );

  const noticeView = (
    <>
      {commit.isPending && <Receipt state="sending" message={t("orgBulk.sending")} />}
      <CommitError error={commit.error} site={(ref) => commit.variables?.find((r) => wpRef(r.at) === ref)?.name} depts={deptWrites(commit.variables ?? []).map((r) => r.name)} />
    </>
  );

  const submitActions = (cancelClass = buttonClass()) => (
    <>
      <Link to="/org" search={{}} className={cancelClass}>{t("orgBulk.cancel")}</Link>
      <Button variant="primary" aria-disabled={!can || undefined} aria-describedby="paste-foot" onClick={() => can && commit.mutate(plan)}>
        {t("orgBulk.submit", { workplaces: counts.workplaces, depts: counts.depts })}
      </Button>
    </>
  );

  return { done, can, planLength: plan.length, foot, receiptView, inputSection, planSection, railSection, noticeView, submitActions };
}
