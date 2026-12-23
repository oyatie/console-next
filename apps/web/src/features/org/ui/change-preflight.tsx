import { useQueries, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtTimeKst } from "@console/i18n/format";
import { RefreshCw } from "lucide-react";
import { ORG_CHANGE_STATUS, labeled } from "../../../lib/labels";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { DocRailBody, DocRailSection } from "../../../ui/patterns/document-decision-parts";
import { changeQuery, changesByStatusQuery, changeUnitId, OPEN_CHANGE_STATUSES } from "../api";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];
type Report = components["schemas"]["OrgChangePreflightReport"];

/**
 * The live preflight of a draft: blockers first, each with the fix this screen can offer, then what to check. Until its
 * first answer it only says it is checking.
 */
export function ChangePreflight({ d, report, checking, error, onRerun, onEdit }: {
  d: Detail;
  report?: Report;
  checking: boolean;
  error?: unknown;
  onRerun: () => void;
  onEdit: () => void;
}) {
  return (
    <DocRailSection label={t("orgChange.preflight")}>
      <PaneHead
        level={3}
        title={t("orgChange.preflight")}
        meta={checking ? t("orgChange.preflight.rerunning") : report && t("orgChange.preflight.at", { at: fmtTimeKst(report.computedAt) })}
        actions={<Button size="sm" disabled={checking} onClick={onRerun}><RefreshCw size={14} aria-hidden />{t("orgChange.preflight.rerun")}</Button>}
      />
      <DocRailBody>
        <div id="preflight" tabIndex={-1} className={css.next} aria-busy={checking || undefined}>
          <CommandError error={error} />
          {report && (
            <div className={css.bar}>
              {report.blockers.length > 0 && <Chip tone="danger">{t("orgChange.preflight.blocked", { count: report.blockers.length })}</Chip>}
              {report.warnings.length > 0 && <Chip tone="warn">{t("orgChange.preflight.warn", { count: report.warnings.length })}</Chip>}
              {report.blockers.length === 0 && <Chip tone="ok">{t("orgChange.preflight.clear")}</Chip>}
            </div>
          )}
          {report && [...report.blockers.map((x) => ({ ...x, tone: "danger" as const })), ...report.warnings.map((x) => ({ ...x, tone: "warn" as const }))].map((x) => (
            <Banner key={x.code} tone={x.tone} title={x.count ? t("orgChange.preflight.item", { label: x.label, count: x.count }) : x.label}>
              {fixFor(d, x.code, x.count ?? 0, onEdit)}
            </Banner>
          ))}
        </div>
      </DocRailBody>
    </DocRailSection>
  );
}

/** The fix this screen knows for a code; any other code shows its label and count only. */
function fixFor(d: Detail, code: string, count: number, onEdit: () => void) {
  const unit = changeUnitId(d);
  if (code === "ORG_UNIT_ACTIVE_MEMBERS" && unit) return <MoveMembersFix d={d} unit={unit} count={count} />;
  if (code === "ORG_UNIT_ACTIVE_CHILDREN" && unit)
    return <div className={css.bar}><Link to="/org" search={{ sel: unit }} className={buttonClass()}>{t("orgChange.preflight.fix.children")}</Link></div>;
  if (code === "FREEZE_WINDOW_REVIEW") return <div className={css.bar}><Button onClick={onEdit}>{t("orgChange.edit")}</Button></div>;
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
