// SPDX-License-Identifier: LicenseRef-Proprietary
/* oxlint-disable react/jsx-no-literals -- Browser-only component fixture. */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { configure, session } from "@console/api";
import { loadCatalog } from "@console/i18n";
import { get } from "../query";
import { queryDefaults } from "./query-defaults";
import { QueryState } from "./query-state";
import { authzApplies, authzQuery } from "../../reference/authz/api";
import { useServedDestinations } from "../../reference/authz/ui/use-documents-served";
import { settingsQuery } from "../../reference/settings/api";
import { useExperienceSync } from "../../experience/store";
import { Button } from "../../ui/button/button";

await loadCatalog("ko");
configure({ baseUrl: location.origin, refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
session.set({
  access_token: `h.${btoa(JSON.stringify({ sub: "user-1", org: "org-1" }))}.s`,
  token_type: "Bearer",
  refresh_expires_at: "2099-01-01T00:00:00Z",
  requires_passkey_setup: false,
  privacy_consent_accepted: true,
});
// The app's rules for refusals and remounts; automatic fault retries are off so a fault shows at once.
const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retry: false } } });

/**
 * A screen shaped like the requests list: it waits for the grants, then keys its list by them. A refused grant read
 * leaves the choice to the server (the grant check fails open), so the whole list is read.
 */
export function Screen() {
  const authz = useQuery({ ...authzQuery, enabled: authzApplies() });
  const all = authz.isError;
  const list = useQuery({ ...get("/api/v1/change-requests", { params: { query: { requester: all ? undefined : "me", limit: 20, offset: 0 } } }), enabled: !authz.isLoading });
  if (authz.isLoading) return <QueryState q={authz}>{() => null}</QueryState>;
  return <section aria-label="requests">{list.data ? `${list.data.total} requests` : "list on its way"}</section>;
}

/** The shell's navigation reader, which joins once its own rail answer lands. */
export function Rail() {
  const [landed, setLanded] = useState(false);
  const { pending } = useServedDestinations(landed);
  return <nav aria-label="rail">{landed ? `rail landed${pending ? ", destinations pending" : ""}` : <Button onClick={() => setLanded(true)}>land rail</Button>}</nav>;
}

export function Grants() {
  const authz = useQuery({ ...authzQuery, enabled: authzApplies() });
  return <QueryState q={authz}>{d => <p>{d.capabilities.length} grants</p>}</QueryState>;
}

/** The shell's experience reads, which it turns off while a route loads and on again when the route lands. */
export function Shell() {
  const [loading, setLoading] = useState(false);
  useExperienceSync(!loading);
  return <Button onClick={() => setLoading(value => !value)}>{loading ? "end route load" : "start route load"}</Button>;
}

/** A drawn screen reading the same settings. */
export function Policy() {
  const settings = useQuery(settingsQuery);
  return <section aria-label="policy"><QueryState q={settings}>{d => <p>{d.items.length} settings</p>}</QueryState></section>;
}

const query = new URL(location.href).searchParams;
const root = query.has("fault") ? () => <Grants /> : query.has("navigate") ? () => <><Shell /><Policy /></> : () => <><Rail /><Screen /></>;
const router = createRouter({ routeTree: createRootRoute({ component: root }), history: createMemoryHistory() });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
