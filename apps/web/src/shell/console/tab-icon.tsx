// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { Banknote, Briefcase, CalendarDays, Clock, FileText, ListChecks, Settings } from "lucide-react";
import { activeLink, type NavLink } from "../nav";
import { normalizeAppPath } from "./tab-href";

export function tabIconForHref(href: string, allLinks: readonly NavLink[]): ReactNode {
  const cut = href.search(/[?#]/);
  const path = normalizeAppPath((cut === -1 ? href : href.slice(0, cut)) || "/");
  const within = (root: string) => path === root || path.startsWith(`${root}/`);
  const matchedHref = path === "/" || path === "/inbox" ? "/" : activeLink(path, allLinks);
  const Icon = path === "/leave" || path === "/attendance" ? CalendarDays
    : path === "/payslips" || within("/payroll") ? Banknote
    : path.startsWith("/approvals/") || within("/audit") ? FileText
    : path === "/me/attendance" ? Clock
    : path === "/me/desk" ? Briefcase
    : within("/account") || within("/setup") ? Settings
    : within("/requests") || path === "/people/requests" ? ListChecks
    : (matchedHref ? allLinks.find(link => link.to === matchedHref)?.icon : undefined) ?? allLinks[0]?.icon;
  return Icon ? <Icon size={14} aria-hidden="true" /> : null;
}
