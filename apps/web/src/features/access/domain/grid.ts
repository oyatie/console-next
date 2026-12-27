// The role editor's permission grid (design §2.6, §9.2): domain rows × view / create & edit / approve / export.
// view is implied by any other level (shown as "included", never a separate choice the user must remember).

import { peopleNamesAccess } from "../../../reference/authz/domain/people-names";
import type { ScopeKind } from "./scope";

export const LEVELS = ["view", "edit", "approve", "export"] as const;
export type Level = (typeof LEVELS)[number];

/** One role line as the editor holds it: the levels the user chose, per domain (view only when chosen on its own). */
export type Chosen = Readonly<Record<string, readonly Level[]>>;

/** The levels a domain grants: what was chosen plus view when any other level is and the domain offers it (grid order). */
export const effective = (chosen: readonly Level[], offered: readonly Level[] = LEVELS): Level[] =>
  LEVELS.filter((l) => chosen.includes(l) || (l === "view" && chosen.length > 0 && offered.includes("view")));

/** view is lit only because another level is chosen (the "included" cell; it cannot be turned off on its own). */
export const autoView = (chosen: readonly Level[]) => !chosen.includes("view") && chosen.some((l) => l !== "view");

/**
 * Toggling one cell. Pressing an auto-included view clears the row (view cannot be removed while a level that needs
 * it stays); any other press flips that level alone.
 */
export function toggle(grid: Chosen, domain: string, level: Level): Chosen {
  const cur = grid[domain] ?? [];
  const next = level === "view" && autoView(cur) ? [] : cur.includes(level) ? cur.filter((l) => l !== level) : [...cur, level];
  const out = { ...grid };
  if (next.length) out[domain] = LEVELS.filter((l) => next.includes(l));
  else delete out[domain];
  return out;
}

/** The lines a save sends: each catalog domain with its effective levels, in catalog order. */
export const toLines = (grid: Chosen, catalog: readonly { domain: string; levels: readonly Level[] }[]) =>
  catalog.filter((d) => grid[d.domain]?.length).map(({ domain, levels }) => ({ domain, levels: effective(grid[domain]!, levels) }));

/** The grid a stored role reads back as: view stays chosen only where it is the row's only level. */
export const fromLines = (lines: readonly { domain: string; levels: readonly Level[] }[]): Chosen =>
  Object.fromEntries(lines.map((l) => [l.domain, l.levels.length > 1 ? l.levels.filter((x) => x !== "view") : [...l.levels]]));

/** Nothing chosen anywhere: a role with no line grants nothing and cannot be saved. */
export const isEmpty = (grid: Chosen) => Object.values(grid).every((v) => !v.length);

/** Where each level of a domain opens something for this customer now: the server's own list. */
type Enforced = { domain: string; enforced?: readonly { level: Level; scope_kinds: readonly ScopeKind[] }[] };
type Offered = Enforced & { grantable: boolean; levels: readonly Level[]; operations: readonly { level: Level }[] };
// shortcut: the release before sends no `enforced`; its operations and the two lists below stand in. Drop them, and the
// fallback in `liveLevels`, one release later.
/** Domains with no console screen in the MVP (Org + HR first): listed as "not yet", never sold as a permission. */
const NO_SCREEN = new Set(["notice", "todo_request"]);
/** Domains whose screen is gated behind a release toggle stay hidden in role setup until released. */
const TOGGLED_SCREEN: Readonly<Record<string, string>> = { integrity: "integrity-findings" };
const hasScreen = (domain: string, releases?: ReadonlySet<string>) =>
  !NO_SCREEN.has(domain) && (!Object.hasOwn(TOGGLED_SCREEN, domain) || Boolean(releases?.has(TOGGLED_SCREEN[domain]!)));
const ROUTE_CLASS: Readonly<Record<string, string>> = { org: "org_structure", exit: "exit" };
/** The approval classes the tenant routes (settings `approval.policy.<class>` = route). */
export type Routed = ReadonlySet<string> | undefined;
/** A routed row's approve cell is an approval (governance-03): the word appears only there. */
export const isRoutedApproval = (domain: string, routed: Routed) => routed instanceof Set && domain in ROUTE_CLASS && routed.has(ROUTE_CLASS[domain]!);
/** Org authority prepares approval; exit confirmation and exception decisions keep their own words. */
export const approveWord = (domain: string, routed: Routed): "routed" | "confirm" | "decide" =>
  (domain === "org" || isRoutedApproval(domain, routed)) ? "routed" : domain === "exit" || domain === "audit" ? "confirm" : "decide";
/**
 * The levels a domain really offers: those the server enforces for this customer. Routing controls execution, not which
 * permissions can be configured.
 */
export const liveLevels = (d: Offered, _routed?: Routed): Level[] =>
  d.enforced
    ? LEVELS.filter((l) => d.enforced!.some((e) => e.level === l))
    : d.levels.filter((l) => (d.operations.some((o) => o.level === l) || (l === "view" && d.operations.length > 0)));
/** A domain a role can hold today: grantable, with a released screen, and at least one level that does something. */
export const sellable = (d: Offered, routed?: Routed, releases?: ReadonlySet<string>) =>
  d.grantable && (d.enforced !== undefined || hasScreen(d.domain, releases)) && liveLevels(d, routed).length > 0;
/** What a role's row opens: the levels chosen and included, without a stored one that opens nothing. */
export const opened = (d: Offered, chosen: readonly Level[]) => effective(chosen, d.levels).filter((l) => liveLevels(d).includes(l));

type Line = { domain: string; levels: readonly Level[] };
const worksAt = (domains: readonly Enforced[], l: Line, level: Level) =>
  domains.find((d) => d.domain === l.domain)?.enforced?.find((e) => e.level === level)?.scope_kinds ?? [];

/**
 * The scope kinds a grant of these lines can name: those at which at least one of them opens something. Every kind stays
 * while no role is picked, and for a server that does not say.
 */
export function rulesFor<R extends { kind: ScopeKind }>(rules: readonly R[], lines: readonly Line[] | undefined, domains: readonly Enforced[]): readonly R[] {
  const kinds = new Set(lines?.flatMap((l) => l.levels.flatMap((level) => worksAt(domains, l, level))));
  return kinds.size ? rules.filter((r) => kinds.has(r.kind)) : rules;
}

/** The part of these lines that opens nothing at `kind`; a view that only came along with another level is not named. */
export const idleAt = (lines: readonly Line[], domains: readonly Enforced[], kind: ScopeKind): Line[] =>
  lines
    .filter((l) => domains.find((d) => d.domain === l.domain)?.enforced)
    .map((l) => ({ ...l, levels: l.levels.filter((v) => !worksAt(domains, l, v).includes(kind) && (v !== "view" || l.levels.length === 1)) }))
    .filter((l) => l.levels.length);
/** Whether these lines name the people they are about to a holder who does not read the directory by them. */
export const namesPeople = (lines: readonly Line[]) =>
  !lines.some((l) => l.domain === "hr_basic") &&
  lines.some((l) => peopleNamesAccess.destinations.some((n) => n.domain === l.domain && (n.level === "view" || l.levels.includes(n.level))));

/** The grid's columns: only levels some sellable domain offers. */
export const liveColumns = (domains: readonly Offered[], routed?: Routed, releases?: ReadonlySet<string>): Level[] =>
  LEVELS.filter((l) => domains.some((d) => sellable(d, routed, releases) && liveLevels(d, routed).includes(l)));

/** What editing a held role changes: per domain, the levels added and the levels taken away. */
export function diffLines(before: Chosen, after: Chosen, order: readonly string[]) {
  return order.flatMap((domain) => {
    const was = effective(before[domain] ?? []);
    const now = effective(after[domain] ?? []);
    const added = now.filter((l) => !was.includes(l));
    const removed = was.filter((l) => !now.includes(l));
    return added.length || removed.length ? [{ domain, added, removed }] : [];
  });
}

const DOMAIN_GROUPS = [
  "org_hr",
  "attendance_leave",
  "payroll_finance",
  "governance",
  "other",
] as const;
export type DomainGroupId = (typeof DOMAIN_GROUPS)[number];

const DOMAIN_GROUP_MAP: Readonly<Record<string, Exclude<DomainGroupId, "other">>> = {
  org: "org_hr",
  hr_basic: "org_hr",
  appointment: "org_hr",
  exit: "org_hr",
  evaluation: "org_hr",
  discipline: "org_hr",
  documents: "org_hr",
  notice: "org_hr",
  todo_request: "org_hr",
  attendance: "attendance_leave",
  leave: "attendance_leave",
  pay: "payroll_finance",
  bank: "payroll_finance",
  sensitive: "payroll_finance",
  access: "governance",
  audit: "governance",
  integrity: "governance",
  settings: "governance",
  exceptions: "governance",
  retention: "governance",
  support_access: "governance",
  tenant: "governance",
};

/** Resolve any catalog domain to a logical enterprise category, falling back to `other` for future domains. */
export const domainGroup = (domain: string): DomainGroupId =>
  Object.hasOwn(DOMAIN_GROUP_MAP, domain) ? DOMAIN_GROUP_MAP[domain]! : "other";

type GroupedDomains<T extends Offered> = { id: DomainGroupId; domains: T[] };

/** Filter sellable domains by search query and granted-only mode, then bucket into ordered category sections. */
export function groupSellableDomains<T extends Offered>(
  domains: readonly T[],
  routed: Routed,
  options?: {
    query?: string;
    grantedOnly?: boolean;
    value?: Chosen;
    textFor?: (domain: string) => string;
    releases?: ReadonlySet<string>;
  },
): GroupedDomains<T>[] {
  const needle = options?.query?.trim().toLowerCase() ?? "";
  const grantedOnly = Boolean(options?.grantedOnly);
  const value = options?.value;
  const textFor = options?.textFor;
  const releases = options?.releases;
  const buckets = new Map<DomainGroupId, T[]>(DOMAIN_GROUPS.map((id) => [id, []]));

  for (const item of domains) {
    if (!sellable(item, routed, releases)) continue;
    if (grantedOnly && !(value?.[item.domain]?.length)) continue;
    if (needle) {
      const hay = `${item.domain} ${textFor ? textFor(item.domain) : ""}`.toLowerCase();
      if (!hay.includes(needle)) continue;
    }
    buckets.get(domainGroup(item.domain))!.push(item);
  }

  return DOMAIN_GROUPS
    .map((id) => ({ id, domains: buckets.get(id)! }))
    .filter((group) => group.domains.length > 0);
}
