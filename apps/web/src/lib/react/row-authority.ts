// SPDX-License-Identifier: LicenseRef-Proprietary
import { notifyManager, type QueryClient } from "@tanstack/react-query";
import type { components } from "@console/api";

import { cachedQueryPath, get, readIdentity } from "../query";
import { advanceReadAuthority, retireReadAnswer } from "./retired-read";

type Projection = components["schemas"]["MeAuthzResponse"];
type Scope = Projection["branch_scope"];
const authz = "/api/v1/me/authz";
const rank = { request_only: 0, limited: 1, allow: 2 };
function covers(now: Scope, was: Scope) {
  if (now === was || now.kind === "all") return true;
  if (was.kind === "all") return false;
  const allowed = new Set(now.branches);
  return (was.branches ?? []).every(branch => allowed.has(branch));
}

function losses(was: Projection, now: Projection): Set<string> | "all" {
  if (!covers(now.branch_scope, was.branch_scope) || was.roles.some(role => !now.roles.includes(role))) return "all";
  const current = new Map(now.capabilities.map(cap => [cap.feature, cap]));
  const lost = new Set<string>();
  for (const old of was.capabilities) {
    const next = current.get(old.feature);
    if (!next || rank[next.permission] < rank[old.permission] || !covers(next.branch_scope, old.branch_scope) ||
      old.org_wide && !next.org_wide || old.scoped && !next.scoped && !next.org_wide) lost.add(old.feature);
  }
  return lost;
}

const watching = new WeakSet<QueryClient>();

// These reads belong to the signed-in person and are independent of business-row authority.
const personal = new Set([authz, "/api/v1/users/me", "/api/v1/me/workspace"]);

/** Scrub answers sent under withdrawn authority, including in-flight reads and inactive pages. */
export function watchRowAuthority(client: QueryClient) {
  if (watching.has(client)) return;
  watching.add(client);
  const cache = client.getQueryCache();
  let cached = cache.getAll().length;
  const projection = get(authz);
  const identity = readIdentity(projection);
  let previous = cache.find({ ...projection, exact: true })?.state.data as Projection | undefined;
  cache.subscribe(event => {
    // A dormant projection can expire before a longer-lived row or an in-flight request.
    if (event.type === "added") { cached++; return; }
    if (event.type === "removed") {
      if (--cached === 0) previous = undefined;
      return;
    }
    if (event.query.queryHash !== identity) return;
    if (event.type !== "updated" || event.action.type !== "success") return;
    const now = event.query.state.data as Projection;
    const was = previous;
    previous = now;
    if (!was || was === now || !now?.user_id || !now.org_id || was.user_id !== now.user_id || was.org_id !== now.org_id) return;
    const lost = losses(was, now);
    if (lost !== "all" && !lost.size) return;
    // A served-only change is local to those mounted surfaces. A role, membership or underlying
    // feature reduction also affects reads with per-field redaction and cached effective access.
    const servedOnly = lost !== "all" && [...lost].every(feature => feature.startsWith("served_"));
    const affected = cache.getAll().filter(query => {
      const path = cachedQueryPath(query);
      if (typeof path !== "string" || !path.startsWith("/api/") || path.startsWith("/api/v1/auth/") || personal.has(path)) return false;
      // Only a read which explicitly declares every served permission governing its response can
      // survive another module's withdrawal. Route admission alone cannot prove per-field visibility.
      const grants = query.meta?.servedReadGrants;
      return !servedOnly || !Array.isArray(grants) || !grants.length || grants.some(feature => lost.has(feature));
    });
    if (!affected.length) return;
    advanceReadAuthority();
    notifyManager.batch(() => {
      // Scrub every prior query first: a keepPreviousData observer can also refer to a different page.
      const placeholders = affected.flatMap(query => query.observers.filter(observer => observer.getCurrentResult().isPlaceholderData));
      for (const query of affected) {
        retireReadAnswer(query.state.data);
        retireReadAnswer(query.resetState.data);
        for (const observer of query.observers) retireReadAnswer(observer.getCurrentResult().data);
        void query.cancel({ silent: true });
        query.setState({ data: undefined, dataUpdatedAt: 0, error: null, fetchStatus: "idle", status: "pending", isInvalidated: true });
      }
      // TanStack memoizes a placeholder on the observer even after its source page is scrubbed.
      for (const observer of placeholders) {
        const options = observer.options;
        observer.setOptions({ ...options, placeholderData: undefined });
        observer.setOptions(options);
      }
      const changed = new Set(affected);
      void client.refetchQueries({ type: "active", predicate: query => changed.has(query) });
    });
  });
}
