// SPDX-License-Identifier: LicenseRef-Proprietary
import { LEVELS, type Level } from "./grid";
import type { Scope } from "./scope";

export const STANDARD_ACTIONS = ["view", "edit", "read_field", "console:configure", "console:deploy"] as const;
export type StandardAction = (typeof STANDARD_ACTIONS)[number];

type AnalyzerScope = Scope & { readonly node_name?: string | null };

type EffectiveEntryLike = {
  domain: string;
  level: string;
  grant_id: string;
  role_id: string;
  role_name_ko: string;
  scope: AnalyzerScope;
  enforcement: string;
  valid_to?: string | null;
  caveats: readonly string[];
};

export type EffectiveGrantSummary = {
  key: string;
  domain: string;
  grant_id: string;
  role_id: string;
  role_name_ko: string;
  scope: AnalyzerScope;
  enforcement: string;
  valid_to?: string | null;
  levels: Level[];
  caveats: string[];
};

/** Combine picked roles with optional comma-separated custom role codes, preserving order and deduplicating. */
export function mergeRoleInputs(selected: readonly string[], customInput: string): string[] {
  const custom = customInput
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
  const out: string[] = [];
  const seen = new Set<string>();
  for (const role of [...selected, ...custom]) {
    const trimmed = role.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}

/** Resolve a policy identifier from Cedar output to a human-readable catalog or draft label while keeping its key visible. */
export function resolvePolicyLabel(
  policyId: string,
  catalog: readonly { id: string; stable_key: string; title: string }[],
  drafts: readonly { id: string; draft_key: string; title: string }[],
): string {
  const hit = catalog.find((c) => c.id === policyId || c.stable_key === policyId);
  if (hit?.title && hit.title !== policyId) return `${hit.title} (${policyId})`;
  const draft = drafts.find(
    (d) =>
      d.id === policyId ||
      `draft:${d.id}` === policyId ||
      d.draft_key === policyId ||
      `draft:${d.draft_key}` === policyId,
  );
  if (draft?.title && draft.title !== policyId) return `${draft.title} (${policyId})`;
  return policyId;
}

/** Collapse flat effective access rows into one provenance-rich row per `(domain, grant_id)` in catalog order. */
export function summarizeEffectiveGrants(
  entries: readonly EffectiveEntryLike[],
  domainOrder: readonly string[],
): EffectiveGrantSummary[] {
  const seenDomains = [...new Set(entries.map((e) => e.domain))];
  const orderedDomains = [
    ...domainOrder.filter((d) => seenDomains.includes(d)),
    ...seenDomains.filter((d) => !domainOrder.includes(d)),
  ];

  const rows: EffectiveGrantSummary[] = [];
  for (const domain of orderedDomains) {
    const domainRows = entries.filter((e) => e.domain === domain);
    const grantIds = [...new Set(domainRows.map((e) => e.grant_id))];
    for (const grantId of grantIds) {
      const mine = domainRows.filter((e) => e.grant_id === grantId);
      const first = mine[0]!;
      const levels = LEVELS.filter((l) => mine.some((x) => x.level === l));
      const caveats = [...new Set(mine.flatMap((x) => x.caveats))];
      rows.push({
        key: `${domain}:${grantId}`,
        domain,
        grant_id: grantId,
        role_id: first.role_id,
        role_name_ko: first.role_name_ko,
        scope: first.scope,
        enforcement: first.enforcement,
        valid_to: first.valid_to,
        levels,
        caveats,
      });
    }
  }
  return rows;
}
