import type { ReactNode } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtClock, fmtDate } from "@console/i18n/format";
import { RefreshCw } from "lucide-react";
import { ORG_CHANGE_STATUS, labeled } from "../../../lib/labels";
import { REFUSED_BEFORE_WRITE } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { OtherChanges } from "../../../reference/org/ui/other-changes";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { Muted } from "../../../ui/muted/muted";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { DocRailBody, DocRailSection } from "../../../ui/patterns/document-decision-parts";
import { changeQuery, changesByStatusQuery, changeUnitId, OPEN_CHANGE_STATUSES } from "../api";
import { findingText } from "../../../reference/org/domain/found";
import { ChangePeople } from "./change-people";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];
type Report = components["schemas"]["OrgChangePreflightReport"];

/**
 * The live preflight of a draft: blockers first, each with whom it is about and the fix this screen can offer, then what to
 * check, then the checks that ran clear. Until its first answer it only says it is checking.
 */
export function ChangePreflight({ d, submits, report, checking, error, onRerun }: {
  d: Detail;
  /** This viewer submits it, so the submit below asks them to tick each warning to confirm. */
  submits: boolean;
  report?: Report;
  checking: boolean;
  error?: unknown;
  onRerun: () => void;
}) {
  const meets = report?.warnings.some((x) => x.code === "OTHER_OPEN_CHANGE");
  const passed = (report?.passed ?? []).flatMap((code) => {
    // The rehearsal ran this change alone: it does not say that the ones it meets do not conflict.
    if (meets && code === "CHANGE_REHEARSED") return [];
    const id = `orgChange.preflight.passed.${code}`;
    return isMessageId(id) ? [t(id)] : [];
  });
  return (
    <DocRailSection label={t("orgChange.preflight")}>
      <PaneHead
        level={3}
        title={t("orgChange.preflight")}
        meta={checking ? t("orgChange.preflight.rerunning") : report && t("orgChange.preflight.at", { at: fmtClock(report.computedAt) })}
        actions={<Button size="sm" disabled={checking} onClick={onRerun}><RefreshCw size={14} aria-hidden />{t("orgChange.preflight.rerun")}</Button>}
      />
      <DocRailBody>
        <div id="preflight" tabIndex={-1} className={css.next} aria-busy={checking || undefined}>
          <CommandError error={error} own={(code) => REFUSED_BEFORE_WRITE.has(code) ? t("orgChange.preflight.busy") : undefined} />
          {report && (
            <div className={css.bar}>
              {report.blockers.length > 0 && <Chip tone="danger">{t("orgChange.preflight.blocked", { count: report.blockers.length })}</Chip>}
              {report.warnings.length > 0 && <Chip tone="warn">{t("orgChange.preflight.warn", { count: report.warnings.length })}</Chip>}
              {passed.length > 0 && <Chip tone="ok">{t("orgChange.preflight.passed", { count: passed.length })}</Chip>}
            </div>
          )}
          {report?.blockers.map((x) => (
            <Finding key={x.code} tone="danger" x={x}>
              {x.people && <div><ChangePeople people={x.people} count={x.count} /></div>}
              {fixFor(d, x.code, x.count)}
            </Finding>
          ))}
          <ChangeWarnings found={report?.warnings.filter((x) => !(submits && x.acknowledge))} />
          {passed.length > 0 && <Muted>{passed.join(" · ")}</Muted>}
        </div>
      </DocRailBody>
    </DocRailSection>
  );
}

/** What a check warns of, each with the changes it meets. */
export const ChangeWarnings = ({ found }: { found?: Report["warnings"] }) => found?.map((x) => (
  <Finding key={x.code} tone="warn" x={x}><OtherChanges found={[x]} /></Finding>
));

const Finding = ({ x, tone, children }: { x: Parameters<typeof findingText>[0]; tone: "danger" | "warn"; children: ReactNode }) =>
  <Banner tone={tone} title={findingText(x)}>{children}</Banner>;

/** The fix this screen knows for a code; any other shows its label and count only. A date is changed beside the submit. */
function fixFor(d: Detail, code: string, count: number) {
  const unit = changeUnitId(d);
  if (code === "ORG_UNIT_ACTIVE_MEMBERS" && unit) return <MoveMembersFix d={d} unit={unit} count={count} />;
  if (code === "ORG_UNIT_ACTIVE_CHILDREN" && unit)
    return <div className={css.bar}><Link to="/org" search={{ sel: unit }} className={buttonClass()}>{t("orgChange.preflight.fix.children")}</Link></div>;
  return null;
}

/**
 * Members block a dissolution until a separate member move is approved and applied. While one is open for the
 * unit, it is named instead of a second fix (one move at a time).
 * the open list is one page of 200; a server `target` filter replaces it (§9).
 */
function MoveMembersFix({ d, unit, count }: { d: Detail; unit: string; count: number }) {
  const open = useQuery(changesByStatusQuery(OPEN_CHANGE_STATUSES, { limit: 200 }));
  const candidates = (open.data?.items ?? []).filter((c) => c.id !== d.id && c.kind === "REORG" && c.target.kind === "ORG_UNIT" && c.target.ref === unit);
  const details = useQueries({ queries: candidates.map((c) => changeQuery(c.id)) });
  const moving = details.map((q) => q.data).find((x) => x?.proposal.some((op) => op.op === "REASSIGN_ORG_UNIT" && op.fromOrgUnit === unit));
  if (moving)
    return (
      <Link to="/org/changes/$id" params={{ id: moving.id }}>
        {t("orgChange.preflight.fix.open", { code: moving.code, status: labeled(ORG_CHANGE_STATUS, moving.status).label, date: fmtDate(moving.effectiveDate) })}
      </Link>
    );
  return (
    <div className={css.bar}>
      <Link to="/org" search={{ sel: unit, act: "reassign" }} className={buttonClass()}>{t("orgChange.preflight.fix.members", { count })}</Link>
      <Link to="/people" search={{ unit }}>{t("orgChange.preflight.fix.split")}</Link>
    </div>
  );
}
