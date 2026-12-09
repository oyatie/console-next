// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
import {
  Award,
  BarChart3,
  Bell,
  Briefcase,
  CalendarRange,
  ClipboardList,
  FileCheck2,
  FileUp,
  LayoutGrid,
  LifeBuoy,
  Mail,
  Megaphone,
  MessageSquare,
  Package,
  Scale,
  Store,
  Vote,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { t, type MessageId } from "@console/i18n";
import type { AppCategory, NavLink } from "../nav";
import m from "./console-apps-launcher.module.css";

const APP_ICON_BY_PATH: Readonly<Record<string, LucideIcon>> = {
  "/reports/kpi": BarChart3,
  "/notices": Megaphone,
  "/notifications": Bell,
  "/polls": Vote,
  "/support": LifeBuoy,
  "/support/request": MessageSquare,
  "/work-orders": Wrench,
  "/work-plans": CalendarRange,
  "/equipment": Wrench,
  "/equipment/import": FileUp,
  "/equipment-3r/units": Package,
  "/equipment-3r/rental-cases": Briefcase,
  "/inspections": ClipboardList,
  "/me/inspections": ClipboardList,
  "/sales/listings": Store,
  "/sales/inquiries": MessageSquare,
  "/consulting": Briefcase,
  "/evaluation": Award,
  "/compliance/evidence": FileCheck2,
  "/compliance": Scale,
  "/settings/mail": Mail,
};

const CATEGORY_ORDER: readonly AppCategory[] = ["operations", "business", "workspace"];
const CATEGORY_LABEL: Record<AppCategory, MessageId> = {
  operations: "shellRoutes.apps.operations",
  business: "shellRoutes.apps.business",
  workspace: "shellRoutes.apps.workspace",
};

/**
 * Lazy-loaded launcher for tenant-enabled, role-accessible vertical apps.
 * Uses the native Popover API with CSS Anchor Positioning progressive enhancement
 * and keeps navigation links in normal Tab order (disclosure, not an ARIA menu).
 */
export function ConsoleAppsLauncher({
  links,
  activeTo,
}: {
  links: readonly NavLink[];
  activeTo?: string;
}) {
  const panelId = useId();
  const btnRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);

  const grouped = useMemo(() => {
    const byCategory = new Map<AppCategory, NavLink[]>();
    for (const link of links) {
      if (!link.appGroup) continue;
      const list = byCategory.get(link.appGroup) ?? [];
      list.push(link);
      byCategory.set(link.appGroup, list);
    }
    return CATEGORY_ORDER
      .map(category => ({ category, label: CATEGORY_LABEL[category], links: byCategory.get(category) ?? [] }))
      .filter(section => section.links.length > 0);
  }, [links]);

  const hasActive = activeTo !== undefined && links.some(link => link.to === activeTo);

  const positionFallback = useCallback(() => {
    const trigger = btnRef.current;
    const panel = panelRef.current;
    if (!trigger || !panel || typeof CSS === "undefined" || CSS.supports("position-area", "block-end")) return;
    const rect = trigger.getBoundingClientRect();
    const size = panel.getBoundingClientRect();
    const gap = 4;
    const pad = 8;
    const topBelow = rect.bottom + gap;
    const top = topBelow + size.height > window.innerHeight - pad && rect.top - size.height - gap >= pad
      ? rect.top - size.height - gap
      : topBelow;
    const maxLeft = Math.max(pad, window.innerWidth - size.width - pad);
    const left = Math.min(Math.max(pad, rect.left), maxLeft);
    panel.style.top = `${Math.round(top)}px`;
    panel.style.left = `${Math.round(left)}px`;
  }, []);

  useEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    const onToggle = (event: Event) => {
      const next = (event as ToggleEvent).newState === "open";
      setOpen(next);
      if (next) positionFallback();
    };
    panel.addEventListener("toggle", onToggle);
    return () => panel.removeEventListener("toggle", onToggle);
  }, [positionFallback]);

  const dismiss = useCallback(() => {
    const panel = panelRef.current as (HTMLDivElement & { hidePopover?: () => void }) | null;
    try {
      panel?.hidePopover?.();
    } catch {
      setOpen(false);
    }
  }, []);

  if (grouped.length === 0) return null;

  return (
    <div className={m.appsWrap}>
      <button
        id="console-apps-trigger"
        ref={btnRef}
        type="button"
        className={m.appsBtn}
        popoverTarget={panelId}
        popoverTargetAction="toggle"
        aria-controls={panelId}
        aria-expanded={open}
        data-active={hasActive || undefined}
      >
        <LayoutGrid size={14} aria-hidden="true" />
        <bdi>{t("shellRoutes.apps")}</bdi>
      </button>
      <div
        ref={panelRef}
        id={panelId}
        popover="auto"
        className={m.appsPop}
        aria-label={t("shellRoutes.apps")}
      >
        <div className={m.appsGrid}>
          {grouped.map(section => {
            const headingId = `${panelId}-${section.category}`;
            return (
              <section key={section.category} className={m.group} aria-labelledby={headingId}>
                <h2 id={headingId} className={m.groupHeading}>{t(section.label)}</h2>
                <ul className={m.groupList}>
                  {section.links.map(link => {
                    const Icon = APP_ICON_BY_PATH[link.to] ?? link.icon;
                    const current = link.to === activeTo;
                    return (
                      <li key={link.to}>
                        <Link
                          to={link.to}
                          className={m.appLink}
                          aria-current={current ? "page" : undefined}
                          onClick={dismiss}
                        >
                          <Icon size={14} className={m.appIcon} aria-hidden="true" />
                          <bdi>{t(link.label)}</bdi>
                        </Link>
                      </li>
                    );
                  })}
                </ul>
              </section>
            );
          })}
        </div>
      </div>
    </div>
  );
}
