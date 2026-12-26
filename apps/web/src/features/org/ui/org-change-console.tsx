// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ORG_CHANGE_KIND, actor, label } from "../../../lib/labels";
import { useReleaseToggle } from "../../../lib/release-toggles";
import type { ReadState } from "../../../lib/react/query-view";
import type { useCan } from "../../../reference/authz/ui/use-can";
import { unitsQuery } from "../../../reference/org/api";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { daysBetween } from "../../../ui/date/days";
import { GateRail } from "../../../ui/gate-rail";
import { KeyValue } from "../../../ui/key-value/key-value";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { DocumentDecision } from "../../../ui/patterns/document-decision";
import { docLinkClass } from "../../../ui/patterns/document-decision-link";
import { DocLinkContent, DocLinkList, DocRailBody, DocRailSection } from "../../../ui/patterns/document-decision-parts";
import { changeQuery, changeUnitId } from "../api";
import { unitPath } from "../domain/preview";
import { authorLabels, changeStatus, type Names } from "../present";
import { AccessMoves } from "./access-moves";
import { ChangeChain, PlannedChain } from "./change-chain";
import { ChangeDocument } from "./change-document";
import { ChangePreflight } from "./change-preflight";
import { ChangeSettlement } from "./change-settlement";
import { OrgChangeHistoryTimeline, OrgChangeNextStep, OrgChangeNotices, OrgChangeReceipt } from "./org-change-parts";
import { useOrgChangeRecord } from "./use-org-change-record";

type Detail = components["schemas"]["OrgChangeDetail"];
const AHEAD = new Set<string>(["DRAFT", "PRECHECKED", "RETURNED", "IN_APPROVAL", "APPROVED"]);

/** One proposal, read top to bottom and decided from the right: what blocks it first, then the one thing to do. */
export function OrgChangeConsole({
  q,
  n,
  can,
  refetch,
}: {
  q: ReadState<Detail>;
  n: Names;
  can: ReturnType<typeof useCan>;
  refetch: () => Promise<{ data?: Detail }>;
}) {
  const d = q.data;
  const orgChrome = useReleaseToggle("org-chrome");
  const st = useOrgChangeRecord(d, n, can);
  // A date that failed is said by its step.
  const statusChip = d && !d.refused ? changeStatus(d) : null;
  const days = d && AHEAD.has(d.status) ? daysBetween(st.today, d.effectiveDate) : 0;
  const effective = d && <time dateTime={d.effectiveDate} className="num">{fmtDate(d.effectiveDate)}{days > 0 && <> · {t("orgChange.rel.ahead", { days })}</>}</time>;
  const back = <Link to="/org" search={{ tab: "changes" }}>{t("structure.tab.changes")}</Link>;
  const chain = d && t("orgChange.chain.title", { n: d.approvalSteps.filter((x) => x.decision === "APPROVED").length, total: d.approvalSteps.length });
  const settledCount = d ? d.settlementItems.filter((x) => x.done).length : 0;
  const settled = d && t("orgChange.settle.title", { n: settledCount, total: d.settlementItems.length });
  const blockers = st.report?.blockers.length ?? 0;

  return (
    <DocumentDecision
      q={q}
      keepOnLoss
      back={{ to: "/org/changes", label: t("structure.tab.changes") }}
      head={{
        title: t("structure.tab.changes"), recordTitle: d ? st.title : undefined,
        titleId: "change-title",
        crumbs: back,
        meta: d ? (
          <>
            <bdi className="num t-semibold">{d.code}</bdi>
            {orgChrome && <bdi>{t("orgChange.docType", { kind: label(ORG_CHANGE_KIND, d.kind) })}</bdi>}
            {statusChip && <Chip tone={statusChip.tone}>{statusChip.label}</Chip>}
            {st.rail && <GateRail steps={st.rail.steps.map((x, i) => ({ ...x, label: `${i + 1} ${x.label}` }))} current={st.rail.current} failed={st.rail.failed} />}
          </>
        ) : undefined,
        actions: st.place && <Link to="/org" search={st.place} className={buttonClass("secondary", { size: "sm" })}>{t("orgChange.openUnit")}</Link>,
      }}
      startWidth="calc(var(--queue-w) * 0.72)"
      decisionWidth="calc(var(--queue-w) * 0.85)"
      start={
        d ? (
          <>
            <DocRailSection label={t("approvals.preview.facts")}>
              <PaneHead title={t("approvals.preview.facts")} />
              <DocRailBody>
                <KeyValue
                  density="dense"
                  readOnly
                  items={[
                    { key: "code", label: t("orgChange.list.col.code"), value: d.code },
                    { key: "date", label: t("orgChange.date"), value: effective },
                    { key: "headcount", label: t("orgChange.headcount"), value: t("orgPropose.diff.count", { count: st.report?.headcount ?? d.headcount }) },
                    { key: "drafter", label: authorLabels(d).by, value: actor(d.draftedByName) },
                    { key: "created", label: authorLabels(d).on, value: fmtDate(d.createdAt) },
                  ]}
                />
              </DocRailBody>
            </DocRailSection>
            {d.approvalSteps.length > 0 && (
              <DocRailSection label={chain!}>
                <PaneHead title={chain} />
                <DocRailBody>
                  <ChangeChain d={d} />
                </DocRailBody>
              </DocRailSection>
            )}
            {st.planned && (
              <DocRailSection label={t("orgChange.chain.planned")}>
                <PaneHead title={t("orgChange.chain.planned")} />
                <DocRailBody>
                  <PlannedChain d={d} steps={st.planned} />
                </DocRailBody>
              </DocRailSection>
            )}
            {/* Drawn once the planned line above it is known, so nothing moves when that lands. */}
            {!st.settling && (
              <aside aria-label={t("orgChange.history")}>
                <PaneHead title={t("orgChange.history")} />
                <DocRailBody>
                  <OrgChangeHistoryTimeline events={d.events} />
                </DocRailBody>
              </aside>
            )}
          </>
        ) : undefined
      }
      document={d ? <ChangeDocument d={d} n={n} report={st.report} settlement={d.settlementItems.length > 0 ? { title: settled!, body: <ChangeSettlement d={d} refetch={refetch} onNote={st.show} flat /> } : undefined} /> : undefined}
      decisionLabel={t("orgChange.next.title")}
      decision={
        d && st.s ? (
          <>
            <PaneHead title={t("orgChange.next.title")} />
            {st.note && <OrgChangeReceipt receipt={st.note} onClose={st.clear} />}
            <OrgChangeNotices
              unsentCount={st.unsent && !st.note ? blockers : 0}
              leftDraftAt={st.leftDraft ? d.updatedAt : null}
            />
            {st.editable && (
              <ChangePreflight
                d={d}
                submits={st.s.kind === "submit"}
                report={st.report}
                checking={st.checking}
                error={st.preflight.error}
                onRerun={() => st.preflight.mutate(undefined)}
              />
            )}
            {!st.settling && (
              <DocRailBody>
                <OrgChangeNextStep d={d} st={st} n={n} refetch={refetch} flat />
              </DocRailBody>
            )}
            {d.proposal.some((op) => op.op === "DISSOLVE_ORG_UNIT") && <AccessMoves id={d.id} draft={st.editable} onKept={() => { if (st.editable) st.preflight.mutate(undefined); }} />}
            {/* The check's answer changes the height above these links: drawn before it, they would move under the pointer. */}
            {!st.settling && <Related d={d} />}
          </>
        ) : undefined
      }
      statusSegments={
        d
          ? [
              { id: "code", tone: "strong", content: d.code },
              ...(statusChip ? [{ id: "status", content: statusChip.label }] : []),
              { id: "effective", content: effective },
              ...(blockers > 0 ? [{ id: "blocked", tone: "attention" as const, content: t("orgChange.preflight.blocked", { count: blockers }) }] : []),
            ]
          : undefined
      }
    />
  );
}

/** What to look at before going on: each unit the change names, and the rejected change it replaces. */
function Related({ d }: { d: Detail }) {
  const units = useQuery(unitsQuery).data?.items ?? [];
  const replaced = useQuery({ ...changeQuery(d.supersedesId ?? ""), enabled: !!d.supersedesId });
  const named = d.proposal.flatMap((op) => ["orgUnitId", "fromOrgUnit", "toOrgUnit", "mergedInto", "parentId"].map((key) => (op as Record<string, unknown>)[key]));
  const ids = [...new Set([changeUnitId(d), ...named])].filter((id): id is string => typeof id === "string");
  const links = ids.flatMap((id) => {
    const path = unitPath(units, id);
    return path ? [{ id, label: path.join(" › ") }] : [];
  });
  if (!links.length && !d.supersedesId) return null;
  return (
    <DocRailSection label={t("orgChange.related")}>
      <PaneHead title={t("orgChange.related")} meta={t("approvals.related.meta")} level={3} />
      <DocLinkList>
        {links.map((x) => (
          <Link key={x.id} to="/org" search={{ sel: x.id }} target="_blank" rel="noopener noreferrer" className={docLinkClass}>
            <DocLinkContent kind={t("shell.link.org")} label={x.label} />
          </Link>
        ))}
        {/* Last in the list: it waits on its own read, so nothing moves when it lands. */}
        {d.supersedesId && replaced.data && (
          <Link to="/org/changes/$id" params={{ id: d.supersedesId }} target="_blank" rel="noopener noreferrer" className={docLinkClass}>
            <DocLinkContent kind={t("orgChange.subject")} label={t("orgChange.supersedes", { code: replaced.data.code })} />
          </Link>
        )}
      </DocLinkList>
    </DocRailSection>
  );
}
