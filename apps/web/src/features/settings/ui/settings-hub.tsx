// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useRouter, useSearch } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { chunk } from "../../../lib/chunk-guard";
import { codeText } from "../../../lib/code-text";
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { ChevronRight } from "lucide-react";
import { myAccessQuery } from "../../../reference/authz/api";
import { BenefitCatalogLink } from "../../../reference/benefits/ui/benefit-catalog-link";
import { settingsForEntityQuery, settingsQuery } from "../../../reference/settings/api";
import { canOpenOvertimeSettings, settingsViews, type SettingsView } from "../../../shell/settings-views";
import { useSettingsHostedLinks, type SettingsHostedLink } from "../../../shell/use-settings-views";
import { QueryState } from "../../../lib/react/query-state";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button-base";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { SettingsPattern } from "../../../ui/patterns/settings";
import {
  formatEntryLabel,
  formatEntryValue,
  parseSettingsSection,
  SETTINGS_SECTIONS,
  settingSectionOf,
  type SettingEntry,
  type SettingSectionId,
} from "../domain/catalog";
import type { SummaryCopy } from "../domain/summaries";
import { ApprovalSettingsCard, ModuleOperationsCard, SettingsCard } from "./settings-cards";
import s from "./settings-hub.module.css";
import { joinLate } from "../../../lib/query";

const settingsCopy: SummaryCopy = (id, values) => (isMessageId(id) ? t(id, values) : t("settingsHub.unknown"));

const PolicyEditSheet = lazy(() => chunk(import("./policy-edit-sheet")).then(m => ({ default: m.PolicyEditSheet })));
const PolicyInspector = lazy(() => chunk(import("./policy-inspector")).then(m => ({ default: m.PolicyInspector })));
const PolicyCategoryPanel = lazy(() => chunk(import("./policy-sections")).then(m => ({ default: m.PolicyCategoryPanel })));
const WorkplaceScopePanel = lazy(() => chunk(import("./policy-sections")).then(m => ({ default: m.WorkplaceScopePanel })));
const ReasonCodesPanel = lazy(() => chunk(import("./policy-reasons-panel")).then(m => ({ default: m.ReasonCodesPanel })));
const PolicySavedReceipt = lazy(() => chunk(import("./policy-reasons-panel")).then(m => ({ default: m.PolicySavedReceipt })));
const SettingsSummaryStrip = lazy(() => chunk(import("./settings-summary-strip")).then(m => ({ default: m.SettingsSummaryStrip })));
const ApprovalPoliciesPanel = lazy(() => chunk(import("./approval-policies-panel")).then(m => ({ default: m.ApprovalPoliciesPanel })));
const ApprovalDelegationsPanel = lazy(() => chunk(import("./approval-delegations-panel")).then(m => ({ default: m.ApprovalDelegationsPanel })));

export function SettingsHub() {
  const access = useQuery(myAccessQuery);
  const hosted = useSettingsHostedLinks();
  const router = useRouter();
  const navigate = useNavigate();
  const search = useSearch({ strict: false }) as { section?: string; key?: string; entity?: string };
  const focus = search.key ? { key: search.key, entity: search.entity } : undefined;
  const section = focus ? (focus.entity ? "workplace" : settingSectionOf(focus.key)) : parseSettingsSection(search.section);
  const routes = Object.values(router.routesByPath);
  const rows = settingsViews(routes, access.data);
  return (
    <SettingsHubView
      rows={rows}
      hosted={hosted}
      showOvertime={canOpenOvertimeSettings(routes, access.data)}
      interactive
      section={section}
      focus={focus}
      onSelectSection={(next) => {
        void navigate({
          to: "/settings",
          search: { section: next === "overview" ? undefined : next },
        });
      }}
    />
  );
}

type InspectState = { entry: SettingEntry; scopeEntityId: string | null; scopeLabel?: string };
type EditState = { entry: SettingEntry; scopeEntityId: string | null; scopeLabel?: string };

export function SettingsHubView({
  rows,
  hosted = [],
  showOvertime = false,
  interactive = false,
  section = "overview",
  focus,
  onSelectSection,
}: {
  rows: readonly SettingsView[];
  hosted?: readonly SettingsHostedLink[];
  showOvertime?: boolean;
  interactive?: boolean;
  section?: SettingSectionId;
  /** The setting a link opened the page for, and the scope it was changed at. */
  focus?: { key: string; entity?: string };
  onSelectSection?: (section: SettingSectionId) => void;
}) {
  const isDesktop = useIsDesktop();
  const approvalPoliciesUi = useReleaseToggle("approval-policies-ui");
  const reading = joinLate(interactive && section !== "overview");
  const settings = useQuery({ ...settingsQuery, enabled: reading });
  const [inspecting, setInspecting] = useState<InspectState | null>(null);
  const [dismissedSection, setDismissedSection] = useState<SettingSectionId | null>(null);
  const [editing, setEditing] = useState<EditState | null>(null);
  const [savedChange, setSavedChange] = useState<{ entry: SettingEntry; change: components["schemas"]["SettingChange"] } | null>(null);

  const cards = (
    <>
      {showOvertime && <Link to="/settings/overtime" className={s.link}>{t("setup.step.overtime")}</Link>}
      {rows.map(row => <SettingsCard key={row.to} row={row} />)}
      {hosted.map(item => (
        <Card key={item.to} title={<Link to={item.to} className={s.link}>{t(item.label)}<ChevronRight size={16} aria-hidden /></Link>} />
      ))}
      <ApprovalSettingsCard onManage={interactive && onSelectSection ? () => onSelectSection("approvals") : undefined} />
      {interactive && onSelectSection && <ModuleOperationsCard onManage={() => onSelectSection("operations")} />}
    </>
  );

  const selectSection = (next: SettingSectionId) => {
    setInspecting(null);
    setDismissedSection(null);
    onSelectSection?.(next);
  };

  const isCategorySection = section === "approvals" || section === "operations" || section === "privacy";
  const scope = inspecting ? inspecting.scopeEntityId : focus?.entity ?? null;
  const scoped = useQuery({ ...settingsForEntityQuery(scope), enabled: reading });
  const autoInspectEntry = !interactive || dismissedSection === section
    ? undefined
    : focus
      ? scoped.data?.items.find((entry) => entry.key === focus.key)
      : isDesktop && isCategorySection
        ? settings.data?.items.find((entry) => entry.key !== "display.experience" && settingSectionOf(entry.key) === section)
        : undefined;
  const activeInspect: InspectState | null = inspecting ?? (autoInspectEntry ? { entry: autoInspectEntry, scopeEntityId: scope } : null);

  const renderPanel = () => {
    if (!interactive || section === "overview") {
      return (
        <div className={s.consolePanel} data-settings-hub="" aria-label={t("shell.settings.basics")}>
          {cards}
        </div>
      );
    }
    if (section === "workplace") {
      return (
        <Suspense fallback={null}>
          <WorkplaceScopePanel
            selectedKey={activeInspect?.entry.key}
            initialScope={focus?.entity}
            onInspect={(entry, scopeEntityId, scopeLabel) => {
              setDismissedSection(null);
              setInspecting({ entry, scopeEntityId, scopeLabel });
            }}
            onEdit={(entry, scopeEntityId, scopeLabel) => setEditing({ entry, scopeEntityId, scopeLabel })}
          />
        </Suspense>
      );
    }
    if (section === "reasons") {
      return (
        <Suspense fallback={null}>
          <ReasonCodesPanel />
        </Suspense>
      );
    }
    return (
      <div className={s.stack}>
        <QueryState q={settings} inline own={() => t("settingsHub.unknown")}>
          {(data) => (
            <Suspense fallback={null}>
              <PolicyCategoryPanel
                category={section}
                entries={data.items}
                canChange={data.can_change}
                selectedKey={activeInspect?.entry.key}
                onInspect={(entry) => {
                  setDismissedSection(null);
                  setInspecting({ entry, scopeEntityId: null });
                }}
                onEdit={(entry) => setEditing({ entry, scopeEntityId: null })}
              />
            </Suspense>
          )}
        </QueryState>
        {section === "approvals" && approvalPoliciesUi && (
          <Suspense fallback={null}>
            <ApprovalPoliciesPanel />
            <ApprovalDelegationsPanel />
          </Suspense>
        )}
      </div>
    );
  };

  const latestInspectedEntry = activeInspect
    ? scoped.data?.items.find((item) => item.key === activeInspect.entry.key) ?? activeInspect.entry
    : null;

  return (
    <SettingsPattern
      q={{ isPending: false, error: null, data: rows, refetch: () => {} }}
      head={{ title: t("shell.link.settings"), actions: interactive ? <BenefitCatalogLink /> : undefined }}
      summary={
        interactive && isCategorySection && settings.data ? (
          <Suspense fallback={null}>
            <SettingsSummaryStrip entries={settings.data.items} />
          </Suspense>
        ) : undefined
      }
      views={
        interactive && onSelectSection ? (
          <nav className={s.viewsNav} aria-label={t("shell.link.settings")}>
            {SETTINGS_SECTIONS.map((id) => (
              <Button
                key={id}
                type="button"
                variant={section === id ? "secondary" : "ghost"}
                aria-current={section === id ? "true" : undefined}
                onClick={() => selectSection(id)}
              >
                {t(`settingsHub.section.${id}`)}
              </Button>
            ))}
            {hosted.map((item) => (
              <Link key={item.to} to={item.to} className={buttonClass("ghost")}>
                {t(item.label)}
              </Link>
            ))}
          </nav>
        ) : undefined
      }
      notes={
        savedChange ? (
          <Suspense fallback={null}>
            <PolicySavedReceipt
              message={t("settingsHub.policy.saved", {
                key: formatEntryLabel(savedChange.entry, settingsCopy),
                value: formatEntryValue(savedChange.entry, savedChange.change.value, settingsCopy),
                date: fmtDateTime(savedChange.change.effective_from),
              })}
              onDismiss={() => setSavedChange(null)}
            />
          </Suspense>
        ) : undefined
      }
      panel={renderPanel()}
      record={
        latestInspectedEntry
          ? {
              id: latestInspectedEntry.key,
              label: formatEntryLabel(latestInspectedEntry, settingsCopy),
              title: formatEntryLabel(latestInspectedEntry, settingsCopy),
              meta: activeInspect?.scopeLabel ?? codeText(`settingsHub.layer.${latestInspectedEntry.source.layer}`, t("settingsHub.unknown")),
              onClose: () => {
                setInspecting(null);
                setDismissedSection(section);
              },
              children: (
                <Suspense fallback={null}>
                  <PolicyInspector
                    entry={latestInspectedEntry}
                    scopeEntityId={activeInspect?.scopeEntityId ?? null}
                    canChange={Boolean(scoped.data?.can_change ?? true)}
                    onEdit={() =>
                      setEditing({
                        entry: latestInspectedEntry,
                        scopeEntityId: activeInspect?.scopeEntityId ?? null,
                        scopeLabel: activeInspect?.scopeLabel,
                      })
                    }
                  />
                </Suspense>
              ),
            }
          : null
      }
      overlays={
        editing ? (
          <Suspense fallback={null}>
            <PolicyEditSheet
              entry={editing.entry}
              scopeEntityId={editing.scopeEntityId}
              scopeLabel={editing.scopeLabel}
              onSaved={(change) => setSavedChange({ entry: editing.entry, change })}
              onClose={() => setEditing(null)}
            />
          </Suspense>
        ) : undefined
      }
    />
  );
}
