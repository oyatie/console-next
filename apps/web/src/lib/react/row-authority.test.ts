// SPDX-License-Identifier: LicenseRef-Proprietary
import { keepPreviousData, QueryClient, QueryObserver } from "@tanstack/react-query";
import type { components } from "@console/api";
import { expect, test, vi } from "vitest";
import { read } from "../query";
import { watchRowAuthority } from "./row-authority";

type Projection = components["schemas"]["MeAuthzResponse"];
const grants = "/api/v1/me/authz";
const records = "/api/v1/finance-gl/vouchers";
const other = "/api/v1/work-orders";
const auth = (branches: string[]): Projection => ({
  org_id: "org", user_id: "person", roles: ["reader"], source: "cedar", authority: "advisory_ui_only",
  branch_scope: { kind: "all" },
  capabilities: [{ feature: "served_finance_vouchers", org_wide: false, scoped: true, permission: "allow", branch_scope: { kind: "branches", branches } }],
});
const load = <T,>(path: string, answer: T, params?: unknown) => read(path, async () => answer, params);
const projection = (client: QueryClient, answer: Projection) => client.fetchQuery({ ...load(grants, answer), staleTime: 0 });
const stored = (client: QueryClient, descriptor: ReturnType<typeof read>) => client.getQueryCache().find({ ...descriptor, exact: true })?.state.data;

test("a reduced grant scrubs active and inactive answers, rejects a late response, and preserves an independent register", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const old = { rows: ["North"] }, detail = load(records, old), page = load(records, old, { after: "cursor" });
  const otherPage = { ...load(other, old), meta: { servedReadGrants: ["served_work_orders"] } };
  const late = Promise.withResolvers<typeof old>(), current = Promise.withResolvers<typeof old>();
  const fetch = vi.fn().mockReturnValueOnce(late.promise).mockReturnValueOnce(current.promise);
  await projection(client, auth(["North"]));
  watchRowAuthority(client);
  await Promise.all([client.fetchQuery(detail), client.fetchQuery(page), client.fetchQuery(otherPage)]);
  const observer = new QueryObserver(client, { ...detail, queryFn: fetch });
  const unsubscribe = observer.subscribe(() => {});
  try {
    const pending = observer.refetch();
    await projection(client, auth(["West"]));
    expect(stored(client, page)).toBeUndefined();
    expect(observer.getCurrentResult().data).toBeUndefined();
    expect(stored(client, otherPage)).toBe(old);
    late.resolve(old);
    await Promise.resolve();
    expect(stored(client, detail)).toBeUndefined();
    current.resolve({ rows: ["West"] });
    await pending;
    await vi.waitFor(() => expect(observer.getCurrentResult().data).toEqual({ rows: ["West"] }));
    expect(fetch).toHaveBeenCalledTimes(2);
  } finally { unsubscribe(); client.clear(); }
});

test("additions, reordering and repeat answers preserve cached records, and a permission downgrade scrubs them", async () => {
  const client = new QueryClient();
  watchRowAuthority(client);
  const row = { value: 1 }, detail = load(records, row), workspace = load("/api/v1/me/workspace", row);
  try {
    await projection(client, auth(["North", "East"]));
    await Promise.all([client.fetchQuery(detail), client.fetchQuery(workspace)]);
    await projection(client, auth(["East", "North"]));
    await projection(client, auth(["East", "North", "South"]));
    await projection(client, auth(["East", "North", "South"]));
    expect(stored(client, detail)).toBe(row);
    const next = auth(["East", "North", "South"]);
    next.capabilities[0]!.permission = "limited";
    await projection(client, next);
    expect(stored(client, detail)).toBeUndefined();
    expect(stored(client, workspace)).toBe(row);
  } finally { client.clear(); }
});

test("a filtered observer stops offering its previous page while the new grant is being checked", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  watchRowAuthority(client);
  await projection(client, auth(["North"]));
  const one = load(records, { title: "North" }, { filter: "one" });
  await client.fetchQuery(one);
  const waiting = Promise.withResolvers<{ title: string }>();
  const two = read(records, () => waiting.promise, { filter: "two" });
  const observer = new QueryObserver(client, { ...one, placeholderData: keepPreviousData });
  const unsubscribe = observer.subscribe(() => {});
  try {
    observer.setOptions({ ...two, placeholderData: keepPreviousData });
    expect(observer.getCurrentResult().isPlaceholderData).toBe(true);
    await projection(client, auth(["West"]));
    expect(observer.getCurrentResult().data).toBeUndefined();
  } finally { waiting.resolve({ title: "West" }); unsubscribe(); client.clear(); }
});

test("a membership reduction clears tagged rows and disabled observers without fetching them", async () => {
  const client = new QueryClient();
  watchRowAuthority(client);
  const detail = { ...load(other, { name: "West" }), meta: { servedReadGrants: ["served_work_orders"] } };
  await projection(client, auth(["North"]));
  await client.fetchQuery(detail);
  const fetch = vi.fn();
  const observer = new QueryObserver(client, { ...detail, queryFn: fetch, enabled: false });
  const stop = observer.subscribe(() => {});
  try {
    const next = auth(["North"]);
    next.branch_scope = { kind: "branches", branches: ["North"] };
    await projection(client, next);
    expect(observer.getCurrentResult().data).toBeUndefined();
    expect(fetch).not.toHaveBeenCalled();
  } finally { stop(); client.clear(); }
});

test("a row is compared with the previous projection even after its authz query expires", async () => {
  const client = new QueryClient();
  watchRowAuthority(client);
  try {
    const policy = load(grants, auth(["North"])), detail = load(records, { name: "North" });
    await Promise.all([client.fetchQuery(policy), client.fetchQuery(detail)]);
    client.removeQueries({ ...policy, exact: true });
    await projection(client, auth(["West"]));
    expect(stored(client, detail)).toBeUndefined();
  } finally { client.clear(); }
});
