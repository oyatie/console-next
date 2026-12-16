// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useId, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { ChevronDown, Search } from "lucide-react";
import { i18n, t } from "@console/i18n";
import { SupportAccessIndicator } from "../../features/support-access/ui/support-access-status";
import { chunk } from "../../lib/chunk-guard";
import { todayKst } from "../../lib/pure/today";
import { useReleaseToggle } from "../../lib/release-toggles";
import { useSingleKeys } from "../../lib/react/use-single-keys";
import { useServedCapability } from "../../reference/authz/ui/use-documents-served";
import { Avatar } from "../../ui/avatar/avatar";
import { Kbd } from "../../ui/kbd/kbd";
import { ModuleNavBar, type ModuleNavItem } from "../../ui/module-nav/module-nav";
import { Skeleton } from "../../ui/skeleton/skeleton";
import { TENANT_NAV } from "../nav";
import s from "./shell.module.css";

function ConsoleBrandMark() {
  return (
    <svg className={s.brandMark} width="18" height="18" viewBox="0 0 18 18" fill="none" aria-hidden="true">
      <rect x="1.25" y="1.25" width="15.5" height="15.5" stroke="currentColor" strokeWidth="1.5" />
      <path d="M1.25 6.5h15.5M6.5 6.5v10.25" stroke="currentColor" strokeWidth="1.5" />
      <rect className={s.brandSquare} x="9.5" y="9.5" width="4.5" height="4.5" />
    </svg>
  );
}

const ConsoleAccountMenu = lazy(() =>
  chunk(import("./console-account-menu")).then(m => ({ default: m.ConsoleAccountMenu })),
);
const ConsoleScopeSwitcher = lazy(() =>
  chunk(import("./console-scope-switcher")).then(m => ({ default: m.ConsoleScopeSwitcher })),
);
const ConsoleNotificationsBell = lazy(() =>
  chunk(import("./console-notifications-bell")).then(m => ({ default: m.ConsoleNotificationsBell })),
);

function formatTodayShort(locale: string): string {
  const iso = todayKst();
  const parsed = new Date(`${iso}T00:00:00Z`);
  if (Number.isNaN(parsed.getTime())) return iso;
  const weekday = new Intl.DateTimeFormat(locale, {
    weekday: "short",
    timeZone: "UTC",
  }).format(parsed);
  return `${iso} (${weekday})`;
}

function ConsoleAccountSlot({
  id,
  name,
  compact = false,
}: {
  id: string;
  name: string;
  compact?: boolean;
}) {
  return (
    <Suspense
      fallback={
        <Link to="/account" className={s.accountBtn}>
          <Avatar name={name} size="sm" tone="accent" />
          {compact ? <span className="sr-only">{name}</span> : <bdi className={s.accountName}>{name}</bdi>}
        </Link>
      }
    >
      <ConsoleAccountMenu id={id} name={name} compact={compact} />
    </Suspense>
  );
}

export function ConsoleTopBar({
  platform,
  restoring,
  defaultHref,
  tenantName,
  tenantPhase,
  scopeLabel,
  profilePending = false,
  navigationState,
  navigationNotice,
  navItems,
  currentModuleTo,
  displayName,
  onNavigate,
  onSearch,
}: {
  platform: boolean;
  restoring: boolean;
  defaultHref: string;
  tenantName?: string;
  tenantPhase?: string;
  /** The places a grant narrower than the tenant reaches, in place of "every legal entity". */
  scopeLabel?: string;
  /**
   * The reader's own read (tenant name, person) has not answered while the bar is drawn, as on a cold route or for a
   * returning reader. The brand and the account draw and grow from their own edges when it lands; the module links stay
   * a skeleton and the search waits, so no control sits where that growth would push it. The navigation landmark stays,
   * and the date keeps its room unseen: the account's growth would push it.
   */
  profilePending?: boolean;
  navigationState: "loading" | "failed" | "ready";
  navigationNotice: ReactNode;
  navItems: readonly ModuleNavItem[];
  currentModuleTo?: string;
  displayName: string;
  onNavigate: (href: string) => void;
  onSearch: () => void;
}) {
  const singleKeys = useSingleKeys();
  const scopeSwitcherEnabled = useReleaseToggle("entity-scope-switcher");
  const notificationsBellEnabled = useReleaseToggle("notifications-bell");
  const searchScopeId = useId();
  const held = !platform && profilePending;
  const notificationsServed = useServedCapability(
    "served_notification_center",
    notificationsBellEnabled && !platform && !held,
  );
  return (
    <header className={s.top} data-surface="chrome" aria-busy={restoring || undefined}>
      {!restoring ? (
        <>
          <Link to={defaultHref} className={s.brand}>
            <ConsoleBrandMark />
            <bdi className={s.brandName}>{platform ? t("app.name") : tenantName ?? t("app.name")}</bdi>
            {!platform && tenantPhase === "SETUP" ? (
              <bdi className={s.phaseBadge}>{t("shell.phase.setup")}</bdi>
            ) : null}
          </Link>

          {!platform ? (
            // A grant narrower than the tenant has no every-entity scope to switch from: the bar names its places.
            scopeSwitcherEnabled && !scopeLabel ? (
              held ? (
                <div className={s.scopeChip}>
                  {t("shell.scope.allEntities")}
                  <ChevronDown size={12} aria-hidden="true" />
                </div>
              ) : (
                <Suspense
                  fallback={
                    <div className={s.scopeChip}>
                      {t("shell.scope.allEntities")}
                      <ChevronDown size={12} aria-hidden="true" />
                    </div>
                  }
                >
                  <ConsoleScopeSwitcher />
                </Suspense>
              )
            ) : (
              <div className={s.scopeChip}><bdi className={s.scopeName}>{scopeLabel ?? t("shell.scope.allEntities")}</bdi></div>
            )
          ) : null}

          <div className={s.navHost}>
            {!platform && (navigationState === "loading" || (held && navigationState !== "failed")) ? (
              <nav aria-label={t("shell.nav")} className={s.navSkeleton}>
                <div className={s.navSkeleton} role="status" aria-busy="true" aria-label={t("common.loading")}>
                  {(TENANT_NAV[0]?.links ?? []).slice(0, 3).map(link => (
                    <div key={link.to} className={s.navSkeletonItem}>
                      <Skeleton decorative bones={["line"]} />
                    </div>
                  ))}
                </div>
              </nav>
            ) : navItems.length > 0 ? (
              <ModuleNavBar
                label={t("shell.nav")}
                items={navItems}
                activeId={currentModuleTo}
                onNavigate={item => onNavigate(item.href)}
                renderLink={(item, props) => (
                  <Link
                    to={item.href}
                    className={props.className}
                    activeOptions={{ exact: item.href !== currentModuleTo }}
                    aria-current={props["aria-current"]}
                    aria-label={props["aria-label"]}
                    aria-describedby={props["aria-describedby"]}
                  >
                    {props.children}
                  </Link>
                )}
              />
            ) : (
              <nav aria-label={t("shell.nav")} />
            )}
            {navigationNotice}
          </div>

          {!platform && !held ? (
            <>
              {/* Named from its words, not aria-label, so a label locator for a searchable thing never lands here. */}
              <button
                type="button"
                className={s.searchField}
                onClick={onSearch}
                aria-describedby={searchScopeId}
                aria-haspopup="dialog"
                aria-keyshortcuts={singleKeys ? "Meta+K Control+K /" : "Meta+K Control+K"}
              >
                <Search size={14} aria-hidden="true" />
                <span className="sr-only">{t("shell.jumpLabel")}</span>
                <bdi className={s.searchText}>{t("shell.searchHint")}</bdi>
                {singleKeys && <Kbd keys="/" />}
              </button>
              <span id={searchScopeId} hidden>{t("shell.jump")}</span>
            </>
          ) : null}

          <div className={s.metaCluster}>
            <bdi className={s.dateText} data-held={held || undefined}>{formatTodayShort(i18n.locale)}</bdi>
            {!platform && !held ? <SupportAccessIndicator /> : null}
            {!platform && !held && notificationsBellEnabled && notificationsServed ? (
              <Suspense fallback={<div className={s.bellHold} aria-hidden="true" />}>
                <ConsoleNotificationsBell />
              </Suspense>
            ) : null}
            <ConsoleAccountSlot id="console-top-account" name={displayName} />
          </div>
        </>
      ) : null}
    </header>
  );
}
