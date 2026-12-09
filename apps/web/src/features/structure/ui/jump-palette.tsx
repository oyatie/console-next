// SPDX-License-Identifier: LicenseRef-Proprietary
import { useDeferredValue, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { Building2, ClipboardPaste, FileText, MapPin, Network, Plus, UserPlus, UserRound } from "lucide-react";
import { t, type MessageId } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { CommandPalette, type PaletteItem, type PaletteSection } from "../../../ui/command-palette/command-palette";
import { get } from "../../../lib/query";
import { requestKey } from "../../../lib/pure/request-key";
import type { RecentDestination } from "../../../shell/recent-destinations";
import { pathTo, type ChartNode } from "../domain/model";
import { findHits } from "../domain/search";
import { useStructure } from "./use-structure";

const ICON = { entity: Building2, site: MapPin, dept: Network, tenant: Network } as const;
const MAX = 6;

const MODULES: readonly [string, MessageId, string, string?][] = [
  ["/", "shell.link.todo", "home todo inbox"],
  ["/approvals", "shell.link.approvals", "approvals"],
  ["/org", "shell.link.org", "org"],
  ["/people", "shell.link.people", "people roster"],
  ["/people/appointments", "shellRoutes.peopleAppointments", "appointments", "/people"],
  ["/attendance", "shell.link.attendance", "attendance"],
  ["/payroll", "shell.link.payroll", "payroll"],
  ["/statutory", "shell.link.statutory", "statutory"],
  ["/settings", "shell.link.settings", "settings"],
  ["/access", "shell.link.access", "access roles", "/settings"],
  ["/audit", "shell.link.audit", "audit", "/settings"],
];

const ACTIONS: readonly [string, string, MessageId, string, string][] = [
  ["action:people-new", "/people/new", "shellRoutes.peopleNew", "new employee", "/people"],
  ["action:payroll-new", "/payroll/runs/new", "shellRoutes.payrollRunNew", "new payroll", "/payroll"],
  ["action:org-change", "/org", "shellRoutes.orgChanges", "org change", "/org"],
  ["action:access-check", "/access/check", "accessCheck.title", "access check", "/settings"],
];

const readRecent = (): RecentDestination[] => {
  try {
    const raw: unknown = typeof sessionStorage !== "undefined" ? JSON.parse(sessionStorage.getItem("console.recentDestinations") ?? "[]") : [];
    return Array.isArray(raw) ? raw.filter((x): x is RecentDestination => typeof x?.path === "string" && x.path.startsWith("/") && typeof x?.label === "string" && x.label.length > 0).slice(0, 5) : [];
  } catch {
    return [];
  }
};

/** People whose name or employee number matches, for the jump palette (a few, newest page). */
const peopleSearchQuery = (q: string) => get("/api/v1/employees", { params: { query: { search: q, limit: 5 } } });

/**
 * ⌘K command palette: recent destinations, core modules, quick actions, org places, people, and request lookup.
 */
export function JumpPalette({ onClose, canOpen }: { onClose: () => void; canOpen?: (to: string, host?: string) => boolean }) {
  const navigate = useNavigate();
  const [q, setQ] = useState("");
  const query = useDeferredValue(q.trim());
  const qLower = query.toLowerCase();
  const request = requestKey(q);
  const { s } = useStructure();
  const people = useQuery({ ...peopleSearchQuery(query), enabled: query.length > 0 });
  const hits = useMemo(() => (s && query ? findHits(s, query).ids.map((id) => s.byId.get(id)!) : []), [s, query]);
  const recent = useMemo(readRecent, []);

  const visit = (path: string) => void navigate({ href: path });
  const match = (label: string, to: string, kw: string) =>
    !qLower || label.toLowerCase().includes(qLower) || to.includes(qLower) || kw.includes(qLower);

  const go = (n: ChartNode) => {
    const at = n.kind === "dept" ? n.siteId : n.kind === "site" ? n.entityId : undefined;
    void navigate({ to: "/org", search: { focus: at, sel: n.id } });
  };
  const place = (n: ChartNode): PaletteItem => {
    const Icon = ICON[n.kind];
    const path = s ? pathTo(s, n.id).slice(1, -1).map((x) => x.name).join(" › ") : "";
    return { id: n.id, icon: <Icon size={16} aria-hidden />, label: n.name, detail: [path, n.kind === "entity" ? n.brn : undefined].filter(Boolean).join(" · "), meta: t("common.headcount", { count: n.headcount }), onAction: () => go(n) };
  };

  const first = hits.find((n) => n.kind === "site" || n.kind === "dept");
  const tasks: PaletteItem[] = [
    ...(first && s?.phase === "SETUP" ? [{ id: "task:add", icon: <Plus size={16} aria-hidden />, label: t("structure.jump.addUnder", { name: first.name }), detail: t("structure.level.dept"), onAction: () => void navigate({ to: "/org", search: { focus: first.id, sel: first.id } }) }] : []),
    ...(first?.unitId ? [{ id: "task:register", icon: <UserPlus size={16} aria-hidden />, label: t("structure.tools.registerLabel", { name: first.name }), onAction: () => void navigate({ to: "/people/new", search: { unit: first.unitId } }) }] : []),
    ...(first?.kind === "site" && first.entityId ? [{ id: "task:open", icon: <FileText size={16} aria-hidden />, label: t("structure.jump.open", { name: first.name }), onAction: () => void navigate({ to: "/org/entities/$id", params: { id: first.entityId! }, search: { wp: first.id } }) }] : []),
    { id: "task:entity", icon: <Plus size={16} aria-hidden />, label: t("structure.tools.addEntity"), onAction: () => void navigate({ to: "/org/entities/new" }) },
    { id: "task:paste", icon: <ClipboardPaste size={16} aria-hidden />, label: t("structure.import.label"), onAction: () => void navigate({ to: "/org", hash: "structure-import" }) },
  ].filter((x) => !query || x.id !== "task:entity" || t("structure.tools.addEntity").includes(query));

  const sections: PaletteSection[] = [
    {
      id: "recent",
      title: t("shellRoutes.jump.recent"),
      items: query ? [] : recent.map(r => ({ id: `recent:${r.path}`, icon: <FileText size={16} aria-hidden />, label: r.label, detail: r.path, onAction: () => visit(r.path) })),
    },
    { id: "entity", title: t("structure.level.entity"), items: hits.filter((n) => n.kind === "entity").slice(0, MAX).map(place) },
    { id: "site", title: t("structure.level.site"), items: hits.filter((n) => n.kind === "site").slice(0, MAX).map(place) },
    { id: "dept", title: t("structure.level.dept"), items: hits.filter((n) => n.kind === "dept").slice(0, MAX).map(place) },
    {
      id: "people",
      title: t("structure.jump.people"),
      items: (people.data?.items ?? []).map((p) => ({
        id: `person:${p.id}`,
        icon: <UserRound size={16} aria-hidden />,
        label: p.name,
        detail: [p.org_unit, p.employee_number && t("structure.jump.number", { n: p.employee_number })].filter(Boolean).join(" · "),
        onAction: () => void navigate({ to: "/people/$id", params: { id: p.id } }),
      })),
    },
    { id: "requests", title: t("requestOutcome.title"), items: request ? [{ id: "request", label: t("requestOutcome.find"), detail: request, onAction: () => void navigate({ to: "/requests/$id", params: { id: request } }) }] : [] },
    {
      id: "modules",
      title: t("shellRoutes.jump.modules"),
      items: MODULES.flatMap(([to, msg, kw, host]) => {
        if (canOpen && !canOpen(to, host)) return [];
        const label = t(msg);
        return match(label, to, kw) ? [{ id: `nav:${to}`, icon: <FileText size={16} aria-hidden />, label, detail: to, onAction: () => visit(to) }] : [];
      }),
    },
    {
      id: "actions",
      title: t("shellRoutes.jump.actions"),
      items: ACTIONS.flatMap(([id, to, msg, kw, host]) => {
        if (canOpen && !canOpen(to, host)) return [];
        const label = t(msg);
        return match(label, to, kw) ? [{ id, icon: <Plus size={16} aria-hidden />, label, detail: to, onAction: () => visit(to) }] : [];
      }),
    },
    { id: "tasks", title: t("structure.jump.tasks"), items: tasks },
  ];

  return (
    <CommandPalette
      open
      onClose={onClose}
      label={t("shell.jumpLabel")}
      placeholder={t("shell.jump")}
      query={q}
      onQuery={setQ}
      sections={sections}
      // People land above the request lookup, modules, actions and tasks: with no place found, the first person becomes the first result.
      pending={people.isLoading && hits.length === 0}
      empty={t("structure.find.none", { q: query })}
      footer={request ? undefined : <span>{t("structure.jump.keys", { total: fmtNumber(hits.length) })}</span>}
    />
  );
}
