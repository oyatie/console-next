// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { ArrowRight } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { label, UNIT_KIND } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import { unitsQuery } from "../../../reference/org/api";
import { Chip } from "../../../ui/chip";
import { addDays } from "../../../ui/date/days";
import { DocSection } from "../../../ui/patterns/document-decision-parts";
import { Table, type Column } from "../../../ui/table";
import { previewChange, transfers, unitPath, type PreviewNode } from "../domain/preview";
import { changeUnitId } from "../api";
import { describeOp, reasonText, type Names } from "../present";
import { ChangePeople } from "./change-people";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];
type Report = components["schemas"]["OrgChangePreflightReport"];
type Unit = components["schemas"]["OrgUnitHead"];
type Effect = NonNullable<Report["effects"]>[number];
type Transfer = { key: string; unit: string; count: number; from: string[]; to?: string[]; people?: Report["blockers"][number]["people"] };

const PREVIEWED = new Set<string>(["CREATE_ORG_UNIT", "RENAME_ORG_UNIT", "MOVE_ORG_UNIT", "DISSOLVE_ORG_UNIT", "REASSIGN_ORG_UNIT"]);
const PENDING = new Set<string>(["DRAFT", "PRECHECKED", "RETURNED", "IN_APPROVAL", "APPROVED", "REJECTED"]);

/** The change as a document, read top to bottom: what changes, whom it transfers, why, what else it alters, then `settlement` where one is kept. */
export function ChangeDocument({ d, n, report, settlement }: { d: Detail; n: Names; report?: Report; settlement?: { title: string; body: ReactNode } }) {
  const read = useQuery(unitsQuery);
  const units = read.data?.items;
  // Today's units show what a change will do only until it is done; after that its steps say what it did.
  const ops = units && PENDING.has(d.status) ? d.proposal.filter((op) => PREVIEWED.has(op.op)) : [];
  // The trees do not say a new unit's kind, nor which unit a merged one lives on in.
  const told = d.proposal.filter((op) => !ops.includes(op) || op.op === "CREATE_ORG_UNIT" || (op.op === "DISSOLVE_ORG_UNIT" && op.mergedInto));
  const stuck = report?.blockers.find((b) => b.code === "ORG_UNIT_ACTIVE_MEMBERS");
  // A submitted change keeps what its check found it to alter.
  const effects = (report ?? d.preflight)?.effects?.filter((x) => isMessageId(`orgChange.effects.${x.code}`)) ?? [];
  const unit = changeUnitId(d);
  const moves: Transfer[] = units && ops.length ? transfers(units, ops).map((x, i) => ({ ...x, key: `${i}` })) : [];
  const left = stuck && unit && units && ops.length ? unitPath(units, unit) : undefined;
  if (left) moves.push({ key: "stuck", unit: unit!, count: stuck!.count, people: stuck!.people, from: left });
  const sections: { title: string; body: ReactNode }[] = [
    {
      title: t("orgChange.proposal"),
      body: !units ? <QueryState q={read} inline>{() => null}</QueryState> : <>
        {told.length > 0 && <ol className={css.ops}>{told.map((op, i) => <li key={i}>{describeOp(op, n)}</li>)}</ol>}
        {ops.length > 0 && <Trees units={units} ops={ops} date={d.effectiveDate} />}
      </>,
    },
    ...(moves.length > 0 ? [{ title: t("orgChange.transfers"), body: <Table label={t("orgChange.transfers")} rows={moves} rowId={(x) => x.key} columns={transferColumns()} mobileLayout="compact" /> }] : []),
    { title: t("orgChange.reason"), body: <blockquote className={css.quote}>{reasonText(d)}</blockquote> },
    ...(effects.length > 0 ? [{ title: t("orgChange.effects"), body: <Table label={t("orgChange.effects")} rows={effects} rowId={(x) => x.code} columns={effectColumns()} mobileLayout="compact" /> }] : []),
    ...(settlement ? [settlement] : []),
  ];
  return sections.map((x, i) => <DocSection key={x.title} label={x.title} title={t("orgChange.section", { n: i + 1, title: x.title })}>{x.body}</DocSection>);
}

const path = (names: string[]) => names.join(" › ");
const transferColumns = (): Column<Transfer>[] => [
  { header: t("orgChange.transfers.who"), card: "title", cell: (x) => (x.people ? <ChangePeople people={x.people} count={x.count} /> : <strong>{t("orgChange.transfers.people", { unit: x.from.at(-1)!, count: x.count })}</strong>) },
  { header: t("orgChange.before"), card: "omit", cell: (x) => path(x.from) },
  { header: t("orgChange.after"), cell: (x) => (x.to ? path(x.to) : <Chip tone="danger">{t("orgChange.transfers.stuck")}</Chip>) },
  { header: t("orgChange.transfers.open"), fit: true, card: "action", cell: (x) => <Link to="/people" search={{ unit: x.unit }} target="_blank" rel="noopener noreferrer">{t("approvals.related.roster")}</Link> },
];

/** What an effect is, over how many grants or people, and whether applying the change alters it. */
const effectColumns = (): Column<Effect>[] => [
  { header: t("orgChange.effects.item"), card: "title", cell: (x) => <strong>{t(`orgChange.effects.${x.code}` as "orgChange.effects.ACCESS_SCOPE")}</strong> },
  { header: t("orgChange.effects.count"), cell: (x) => (x.code === "ACCESS_SCOPE" ? t("orgChange.effects.ACCESS_SCOPE.count", { count: x.count }) : t("orgPropose.diff.count", { count: x.count })) },
  { header: t("orgChange.effects.result"), fit: true, cell: (x) => <Chip tone={x.count > 0 ? "warn" : "neutral"}>{t(x.count > 0 ? "orgChange.effects.changed" : "orgChange.effects.same")}</Chip> },
];

type Line = { key: string; node: PreviewNode; depth: number };
const lines = (nodes: PreviewNode[], depth = 0, at = ""): Line[] => nodes.flatMap((node) => {
  const key = `${at}/${node.id}`;
  return [{ key, node, depth }, ...lines(node.children, depth + 1, key)];
});

/** The units the change touches, as they are today and as they will be, side by side; what is only new has no before. */
function Trees({ units, ops, date }: { units: Unit[]; ops: Detail["proposal"]; date: string }) {
  const { before, after } = previewChange(units, ops);
  const isNew = ops.every((op) => op.op === "CREATE_ORG_UNIT");
  if (!after.length) return null;
  return (
    <div className={css.trees}>
      {!isNew && <><Table label={t("orgChange.before")} mobileLayout="rows" rows={lines(before)} rowId={(x) => x.key} columns={treeColumns(t("orgChange.before"), t("orgChange.until", { date: fmtDate(addDays(date, -1)) }))} />
      <ArrowRight size={16} aria-hidden /></>}
      <Table label={t("orgChange.after")} mobileLayout="rows" rows={lines(after)} rowId={(x) => x.key} columns={treeColumns(t("orgChange.after"), t("orgChange.after.from", { date: fmtDate(date) }))} />
    </div>
  );
}

const unitName = (n: PreviewNode) => (n.kind === "COMPANY" ? label(UNIT_KIND, n.kind) : n.name);
const treeColumns = (header: string, when: string): Column<Line>[] => [
  { header, cell: ({ node, depth }) => <div className={css.unit} data-depth={Math.min(depth, 3) || undefined} data-gone={node.mark === "dissolved" || undefined}>{node.mark || node.delta ? <strong>{unitName(node)}</strong> : unitName(node)}</div> },
  {
    header: <bdi className={css.nowrap}>{when}</bdi>,
    fit: true,
    type: "num",
    cell: ({ node }) => (
      <div className={css.counted}>
        {node.mark === "dissolved" && node.count > 0 ? <Chip tone="danger">{t("orgChange.transfers.stuck")}</Chip>
          : node.delta ? <Chip tone="info">{t(node.delta > 0 ? "orgPropose.diff.chip.plus" : "orgPropose.diff.chip.minus", { count: Math.abs(node.delta) })}</Chip> : null}
        {node.mark && <Chip tone={node.mark === "dissolved" ? "neutral" : "info"}>{t(`orgPropose.diff.chip.${node.mark}`)}</Chip>}
        <data className="num" value={node.count}>{t("orgPropose.diff.count", { count: node.count })}</data>
      </div>
    ),
  },
];
