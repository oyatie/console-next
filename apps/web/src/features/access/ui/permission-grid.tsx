// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { codeText } from "../../../lib/labels";
import { useReleasedToggles } from "../../../lib/release-toggles";
import { Button, Check } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { SearchField } from "../../../ui/search/search-field";
import { Table } from "../../../ui/table";
import type { AccessCatalogDomain } from "../api";
import { approveWord, autoView, effective, groupSellableDomains, liveColumns, liveLevels, sellable, toggle, toLines, type Chosen, type DomainGroupId, type Level, type Routed } from "../domain/grid";
import { domainHelp, domainText, exitOpens, levelText, recordsOpen, withoutRecords } from "../present";
import s from "./access.module.css";

/**
 * Permission matrix: sellable domains grouped by enterprise category with live search and a selected-only filter.
 * A level not offered is absent, not disabled. Choosing edit, approve, or export implies view; pressing that cell
 * clears the row.
 */
export function PermissionGrid({
  domains,
  value,
  routed,
  payrollReady = false,
  onChange,
}: {
  domains: readonly AccessCatalogDomain[];
  value: Chosen;
  routed: Routed;
  payrollReady?: boolean;
  onChange: (next: Chosen) => void;
}) {
  const [query, setQuery] = useState("");
  const [grantedOnly, setGrantedOnly] = useState(false);
  const [collapsed, setCollapsed] = useState<ReadonlySet<DomainGroupId>>(() => new Set());
  const releases = useReleasedToggles();

  const sellableDomains = domains.filter((d) => sellable(d, routed, releases));
  const grantedCount = sellableDomains.filter((d) => (value[d.domain]?.length ?? 0) > 0).length;
  const groups = groupSellableDomains(domains, routed, {
    query,
    grantedOnly,
    value,
    textFor: (domain) => `${domainText(domain)} ${domainHelp(domain)}`,
    releases,
  });
  const filtering = Boolean(query.trim()) || grantedOnly;
  // Leave has a line of its own; until it can be granted, the group must not promise it.
  const groupText = (id: DomainGroupId) =>
    id === "attendance_leave" && !sellableDomains.some((d) => d.domain === "leave") ? domainText("attendance") : t(`accessGrants.grid.group.${id}`);
  const allCollapsed = groups.length > 0 && groups.every((g) => collapsed.has(g.id));

  const toggleGroup = (id: DomainGroupId) => {
    if (filtering) return;
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleAllGroups = () => {
    if (allCollapsed) setCollapsed(new Set());
    else setCollapsed(new Set(groups.map((g) => g.id)));
  };

  const word = (d: AccessCatalogDomain, l: Level) => {
    if (l !== "approve") return levelText(l);
    const fallback = t(`access.grid.approve.${approveWord(d.domain, routed)}`);
    const operation = d.operations.find(op => op.level === l)?.operation;
    return operation ? codeText(`accessCodes.operation.${operation}`, fallback) : fallback;
  };

  const cell = (d: AccessCatalogDomain, l: Level) => {
    if (!liveLevels(d, routed).includes(l)) return null;
    const chosen = value[d.domain] ?? [];
    const on = effective(chosen).includes(l);
    const auto = l === "view" && autoView(chosen);
    return (
      <Check
        checked={on}
        aria-label={t(auto ? "access.grid.cell.auto" : "access.grid.cell", { domain: domainText(d.domain), level: word(d, l) })}
        onChange={() => onChange(toggle(value, d.domain, l))}
      >
        {auto ? <bdi className={s.nowrap}>{t("access.grid.auto")}</bdi> : null}
      </Check>
    );
  };

  const columns = [
    {
      header: t("access.grid.domain"),
      cell: (d: AccessCatalogDomain) => (
        <>
          <strong>{domainText(d.domain)}</strong>
          <small className={s.help}>{domainHelp(d.domain)}</small>
          {d.domain === "hr_basic" && value.hr_basic?.includes("edit") ? <small className={s.help}>{recordsOpen()}</small> : null}
          {d.domain === "exit" && value.exit?.length ? <small className={s.help}>{exitOpens(value.exit)}</small> : null}
          {d.domain === "appointment" && withoutRecords(d.domain, toLines(value, domains)) ? <small className={s.help}>{t("accessGrants.appointment")}</small> : null}
          {d.domain === "access" && withoutRecords(d.domain, toLines(value, domains)) ? <small className={s.help}>{t("accessGrants.manage.records")}</small> : null}
        </>
      ),
    },
    ...liveColumns(domains, routed, releases).map((l) => ({
      header: levelText(l),
      fit: true,
      cell: (d: AccessCatalogDomain) => cell(d, l),
    })),
  ];

  return (
    <div className={s.gridWrap}>
      {sellableDomains.length > 0 && (
        <div className={s.filters}>
          <SearchField label={t("accessGrants.grid.search")} value={query} onChange={setQuery} className={s.findField} />
          <Button
            role="switch"
            aria-checked={grantedOnly}
            size="sm"
            variant={grantedOnly ? "primary" : "ghost"}
            onClick={() => setGrantedOnly((prev) => !prev)}
          >
            {t("accessGrants.grid.grantedOnly", { count: grantedCount })}
          </Button>
          {groups.length > 1 && !filtering && (
            <Button size="sm" variant="ghost" onClick={toggleAllGroups}>
              {t(allCollapsed ? "accessGrants.grid.expandAll" : "accessGrants.grid.collapseAll")}
            </Button>
          )}
        </div>
      )}
      {groups.length === 0 && filtering ? (
        <EmptyState
          title={t("accessGrants.grid.empty")}
          reason={t(grantedOnly && !query.trim() ? "accessGrants.grid.empty.granted" : "accessGrants.grid.empty.search")}
          actions={
            <Button size="sm" variant="ghost" onClick={() => { setQuery(""); setGrantedOnly(false); }}>
              {t("accessGrants.reset")}
            </Button>
          }
        />
      ) : (
        <Table
          label={t("access.grid.label")}
          rows={[]}
          groups={groups.map((g) => {
            const isCollapsed = !filtering && collapsed.has(g.id);
            const groupGranted = g.domains.filter((d) => (value[d.domain]?.length ?? 0) > 0).length;
            return {
              id: g.id,
              header: (
                <Button
                  size="sm"
                  variant="ghost"
                  className={s.gridGroupBtn}
                  disabled={filtering}
                  aria-expanded={!isCollapsed}
                  onClick={() => toggleGroup(g.id)}
                >
                  {isCollapsed ? <ChevronRight size={14} aria-hidden /> : <ChevronDown size={14} aria-hidden />}
                  <strong>{groupText(g.id)}</strong>
                  <bdi className={`muted num ${s.gridGroupCount}`}>{t("accessGrants.grid.groupCount", { granted: groupGranted, total: g.domains.length })}</bdi>
                </Button>
              ),
              rows: isCollapsed ? [] : g.domains,
            };
          })}
          rowId={(d) => d.domain}
          columns={columns}
        />
      )}
      {!payrollReady && domains.some((d) => d.domain === "pay" && sellable(d, routed, releases)) && (
        <small className={`${s.help} ${s.pad}`}>{t("payroll.accessInactive")}</small>
      )}
    </div>
  );
}
