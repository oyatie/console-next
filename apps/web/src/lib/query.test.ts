import { expect, test, vi } from "vitest";
import { InfiniteQueryObserver, QueryClient, QueryObserver } from "@tanstack/react-query";
import { ApiError, api, configure, unwrap } from "@console/api";
import { queryDefaults } from "./react/query-defaults";
import { cursorPages, cursorRead, fetchSharedRead, freshOnOpen, get, invalidatePaths, invalidateWhere, joinLate, navigationRead, offsetRead, queryPath, read, readIdentity, underPath } from "./query";

test("a path prefix covers the path and everything under it, not a sibling that shares its text", () => {
  const employees = underPath("/api/v1/employees");
  expect(employees(["/api/v1/employees", { query: { limit: 1 } }])).toBe(true);
  expect(employees(["/api/v1/employees/{id}", { path: { id: "e1" } }])).toBe(true);
  expect(employees(["/api/v1/employees/{id}/lifecycle-events", null])).toBe(true);
  expect(employees(["/api/v1/employees-import", null])).toBe(false);
  expect(employees(["/api/v1/directory/people", null])).toBe(false);
  expect(employees(["employees"])).toBe(false);
});

test("read identity follows date coordinates without depending on descriptor object identity", () => {
  const at = (as_of: string, known_at?: string) => get("/api/v1/org-structure", { params: { query: { as_of, known_at } } });
  expect(readIdentity(at("2026-10-09"))).toBe(readIdentity(at("2026-10-09")));
  expect(readIdentity(at("2026-10-09"))).not.toBe(readIdentity(at("2026-09-09")));
  expect(readIdentity(at("2026-10-09"))).not.toBe(readIdentity(at("2026-10-09", "2026-09-15")));
});

test("a cached refusal settles arrival without asking the refused read again", async () => {
  let reads = 0;
  const client = new QueryClient({ defaultOptions: { queries: queryDefaults } });
  const descriptor = { ...get("/api/v1/onboarding/checklist"), queryFn: async () => {
    reads++;
    throw new ApiError(403, "forbidden", "forbidden");
  }, refetchOnMount: "always" as const };
  await client.fetchQuery(descriptor).catch(() => undefined);
  const observer = new QueryObserver(client, descriptor);
  const unsubscribe = observer.subscribe(() => undefined);
  const arrival = freshOnOpen(observer.getCurrentResult());
  expect(arrival.isPending).toBe(false);
  expect(arrival.error).toMatchObject({ status: 403 });
  expect(reads).toBe(1);
  unsubscribe();
  client.clear();
});

test("a reader that joins late leaves a refused read refused, where turning enabled on would ask again", async () => {
  const refused = new ApiError(403, "forbidden", "refused", [], undefined, false);
  const settings = get("/api/v1/settings");
  for (const late of ["joinLate", "enabled"] as const) {
    const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retry: false } } });
    const queryFn = vi.fn(async () => { throw refused; });
    const screen = new QueryObserver(client, { ...settings, queryFn });
    const stop = screen.subscribe(() => {});
    await vi.waitFor(() => expect(screen.getCurrentResult().isError).toBe(true));
    const gate = (on: boolean) => late === "joinLate" ? joinLate(on) : on;
    const shell = new QueryObserver(client, { ...settings, queryFn, enabled: gate(false) });
    const leave = shell.subscribe(() => {});
    shell.setOptions({ ...settings, queryFn, enabled: gate(true) });
    await new Promise(resolve => setTimeout(resolve, 0));
    // TanStack refetches a failed read when enabled turns on, skipping retryOnMount, and puts it back to pending.
    expect(queryFn).toHaveBeenCalledTimes(late === "joinLate" ? 1 : 2);
    if (late === "joinLate") expect(screen.getCurrentResult()).toMatchObject({ status: "error", fetchStatus: "idle" });
    stop();
    const asked = queryFn.mock.calls.length;
    shell.setOptions({ ...settings, queryFn, enabled: gate(false) });
    await invalidateWhere(client, path => path === queryPath(settings));
    // A live change still reaches the failed read through a late reader whose gate is off; a plain disabled reader leaves it.
    expect(queryFn).toHaveBeenCalledTimes(asked + (late === "joinLate" ? 1 : 0));
    leave();
  }
});

test("a reader that joins late still starts a read nobody has asked for, and refreshes one that has an answer", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retry: false } } });
  const settings = get("/api/v1/settings");
  const queryFn = vi.fn(async () => ({ items: [] }));
  const shell = new QueryObserver(client, { ...settings, queryFn, enabled: joinLate(false) });
  const leave = shell.subscribe(() => {});
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(queryFn).not.toHaveBeenCalled();
  shell.setOptions({ ...settings, queryFn, enabled: joinLate(true) });
  await vi.waitFor(() => expect(shell.getCurrentResult().isSuccess).toBe(true));
  shell.setOptions({ ...settings, queryFn, enabled: joinLate(false) });
  shell.setOptions({ ...settings, queryFn, enabled: joinLate(true) });
  await vi.waitFor(() => expect(queryFn).toHaveBeenCalledTimes(2));
  expect(shell.getCurrentResult().status).toBe("success");
  leave();
});

test("regression (row editor closing on the old row): a read under two prefixes is re-read once, and the first prefix's promise waits for it", async () => {
  const qc = new QueryClient();
  let fetches = 0;
  let land = () => {};
  const rowsRead = read("/api/v1/employees/{id}/register-facts", () => (fetches++, fetches === 1 ? Promise.resolve("old") : new Promise<string>((r) => (land = () => r("new")))));
  const observer = new QueryObserver(qc, rowsRead);
  const off = observer.subscribe(() => {});
  await vi.waitFor(() => expect(observer.getCurrentResult().data).toBe("old"));
  const [rows, rest] = invalidatePaths(qc, ["/api/v1/employees/{id}/register-facts", "/api/v1/employees"]);
  await rest;
  let settled = false;
  void rows!.then(() => (settled = true));
  await Promise.resolve();
  expect(settled, "the rows' read has not landed yet").toBe(false);
  land();
  await rows;
  expect(observer.getCurrentResult().data).toBe("new");
  expect(fetches, "one re-read, not a second that cancels the first").toBe(2);
  off();
});

test("wrapped reads keep different run parameters in separate cache entries", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  const at = (id: string) => read("/api/v1/employee-import-runs/{run_id}/rollback/preview", async () => id, { path: { run_id: id } });
  expect(await client.fetchQuery(at("first"))).toBe("first");
  expect(await client.fetchQuery(at("second"))).toBe("second");
  expect(readIdentity(at("first"))).not.toBe(readIdentity(at("second")));
});

test("a wrapped cursor read derives its key and passes the next cursor", async () => {
  let seen: string | undefined;
  const descriptor = cursorRead("/api/v1/example", { flagged: true }, async cursor => {
    seen = cursor;
    return { next_cursor: "next" };
  });
  expect(JSON.parse(readIdentity(descriptor))).toEqual(["/api/v1/example", { query: { flagged: true } }, "cursor"]);
  const first = await descriptor.queryFn({ pageParam: undefined });
  expect(descriptor.getNextPageParam(first)).toBe("next");
  await descriptor.queryFn({ pageParam: "next" });
  expect(seen).toBe("next");
});

test("background invalidation refreshes page facts while navigation facts wait for a successful command", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  let state = "blocked";
  const descriptor = { ...get("/api/v1/onboarding/checklist"), queryFn: async () => state };
  const page = new QueryObserver(client, descriptor);
  const rail = new QueryObserver(client, navigationRead(descriptor));
  const off = [page.subscribe(() => {}), rail.subscribe(() => {})];
  try {
    await vi.waitFor(() => expect(rail.getCurrentResult().data).toBe("blocked"));
    state = "todo";
    await invalidateWhere(client, path => path === queryPath(descriptor));
    expect(page.getCurrentResult().data).toBe("todo");
    expect(rail.getCurrentResult().data).toBe("blocked");
    await Promise.all(invalidatePaths(client, ["/api/v1/onboarding"]));
    expect(rail.getCurrentResult().data).toBe("todo");
  } finally { off.forEach(unsubscribe => unsubscribe()); client.clear(); }
});

test("a command re-reads the menu's own read before its other reads, and answers by prefix order all the same", async () => {
  const qc = new QueryClient();
  const asked: string[] = [];
  const watch = (path: Parameters<typeof read>[0], meta?: Record<string, unknown>) => {
    const observer = new QueryObserver(qc, { ...read(path, async () => (asked.push(path), path)), staleTime: Infinity, initialData: path, meta });
    return observer.subscribe(() => {});
  };
  const stops = [watch("/api/v1/org-structure"), watch("/api/v1/employees"), watch("/api/v1/onboarding/modules", { rail: true })];
  try {
    const reads = invalidatePaths(qc, ["/api/v1/org-structure", "/api/v1/employees", "/api/v1/onboarding"]);
    expect(reads).toHaveLength(3);
    await Promise.all(reads);
    expect(asked).toEqual(["/api/v1/onboarding/modules", "/api/v1/org-structure", "/api/v1/employees"]);
  } finally {
    stops.forEach(stop => stop());
  }
});

test("live invalidateWhere marks deep cursor queries (>10 pages) stale without refetching, while <=10 pages and invalidatePaths refetch", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
  const makeDescriptor = (key: string, pageCount: number) => {
    let fetches = 0;
    const descriptor = cursorRead(key, {}, async cursor => {
      fetches++;
      const index = cursor ? Number(cursor) : 1;
      return { items: [index], next_cursor: index < pageCount ? String(index + 1) : null };
    });
    return { descriptor, reads: () => fetches };
  };
  const shallow = makeDescriptor("/api/v1/employees-shallow", 10);
  const deep = makeDescriptor("/api/v1/employees", 11);
  const shallowObs = new InfiniteQueryObserver(client, shallow.descriptor);
  const deepObs = new InfiniteQueryObserver(client, deep.descriptor);
  const off = [shallowObs.subscribe(() => {}), deepObs.subscribe(() => {})];
  try {
    await vi.waitFor(() => expect(shallowObs.getCurrentResult().data?.pages.length).toBe(1));
    await vi.waitFor(() => expect(deepObs.getCurrentResult().data?.pages.length).toBe(1));
    for (let i = 1; i < 10; i++) await shallowObs.fetchNextPage();
    await vi.waitFor(() => expect(shallowObs.getCurrentResult().data?.pages.length).toBe(10));
    for (let i = 1; i < 11; i++) await deepObs.fetchNextPage();
    await vi.waitFor(() => expect(deepObs.getCurrentResult().data?.pages.length).toBe(11));
    expect(shallow.reads()).toBe(10);
    expect(deep.reads()).toBe(11);

    await invalidateWhere(client, path => path === "/api/v1/employees-shallow" || path === "/api/v1/employees");
    expect(shallow.reads()).toBe(20);
    expect(deep.reads()).toBe(11);
    expect(deepObs.getCurrentResult().isStale).toBe(true);

    await Promise.all(invalidatePaths(client, ["/api/v1/employees"]));
    expect(deep.reads()).toBe(22);
  } finally { off.forEach(unsubscribe => unsubscribe()); client.clear(); }
});

test("a first read nobody waits for any more is aborted at the network, and a direct call still reads", async () => {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  const sent: Request[] = [];
  vi.stubGlobal("fetch", (request: Request) => {
    sent.push(request);
    if (sent.length > 1) return Promise.resolve(Response.json({ steps: [] }));
    return new Promise((_, reject) => request.signal.addEventListener("abort", () => reject(request.signal.reason), { once: true }));
  });
  const client = new QueryClient({ defaultOptions: { queries: queryDefaults } });
  try {
    const unsubscribe = new QueryObserver(client, get("/api/v1/onboarding/checklist")).subscribe(() => undefined);
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    unsubscribe();
    expect(sent[0]!.signal.aborted).toBe(true);
    await expect(get("/api/v1/onboarding/checklist").queryFn()).resolves.toEqual({ steps: [] });
    // A caller that hands over its own signal (a wrapper that already took the query's) still ends the request with it.
    await get("/api/v1/onboarding/checklist").queryFn({ signal: AbortSignal.abort() }).catch(() => undefined);
    expect(sent.at(-1)!.signal.aborted).toBe(true);
  } finally { vi.unstubAllGlobals(); client.clear(); }
});

test("a re-read of a read already answered finishes after its reader leaves, so a return shows what it read", async () => {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  const sent: Request[] = [];
  let answer!: (response: Response) => void;
  vi.stubGlobal("fetch", (request: Request) => {
    sent.push(request);
    if (sent.length === 1) return Promise.resolve(Response.json({ steps: [] }));
    return new Promise<Response>((resolve) => (answer = resolve));
  });
  const client = new QueryClient({ defaultOptions: { queries: queryDefaults } });
  const reader = new QueryObserver(client, get("/api/v1/onboarding/checklist"));
  try {
    const unsubscribe = reader.subscribe(() => undefined);
    await vi.waitFor(() => expect(reader.getCurrentResult().data).toEqual({ steps: [] }));
    // A write's re-read is in flight when the screen is left.
    void invalidatePaths(client, ["/api/v1/onboarding"]);
    await vi.waitFor(() => expect(sent).toHaveLength(2));
    unsubscribe();
    expect(sent[1]!.signal.aborted, "the re-read keeps going").toBe(false);
    answer(Response.json({ steps: [{ key: "written" }] }));
    const [cached] = client.getQueryCache().getAll();
    await vi.waitFor(() => expect(cached!.state).toMatchObject({ data: { steps: [{ key: "written" }] }, isInvalidated: false, fetchStatus: "idle" }));
  } finally { vi.unstubAllGlobals(); client.clear(); }
});

test.each<[string, (client: QueryClient) => { subscribe: (listener: () => void) => () => void }]>([
  ["cursorPages", client => new InfiniteQueryObserver(client, cursorPages("/api/v1/me/action-inbox", { filter: "turn" }))],
  ["offsetRead", client => new InfiniteQueryObserver(client, offsetRead("/api/v1/users", {}, (offset, signal) => unwrap(api.GET("/api/v1/users", { params: { query: { offset } }, signal }))))],
  ["read", client => new QueryObserver(client, read("/api/v1/users", ({ signal } = {}) => unwrap(api.GET("/api/v1/users", { signal }))))],
])("a %s read nobody waits for any more is aborted at the network", async (_, observe) => {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  const sent: Request[] = [];
  vi.stubGlobal("fetch", (request: Request) => {
    sent.push(request);
    return new Promise((_, reject) => request.signal.addEventListener("abort", () => reject(request.signal.reason), { once: true }));
  });
  const client = new QueryClient({ defaultOptions: { queries: queryDefaults } });
  try {
    const unsubscribe = observe(client).subscribe(() => undefined);
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    unsubscribe();
    expect(sent[0]!.signal.aborted).toBe(true);
  } finally { vi.unstubAllGlobals(); client.clear(); }
});

// The shell's identity read: a page reader of /users/me and the rail's snapshot that joins the same request, whose first
// request waits until it is aborted.
function sharedMe() {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  const sent = { count: 0 };
  vi.stubGlobal("fetch", async (request: Request) => {
    if (++sent.count === 1) await new Promise((_, reject) => request.signal.addEventListener("abort", () => reject(request.signal.reason), { once: true }));
    return Response.json({ id: "me" });
  });
  const client = new QueryClient({ defaultOptions: { queries: queryDefaults } });
  const base = get("/api/v1/users/me");
  const shared = { ...navigationRead(base), refetchOnMount: true as const,
    queryFn: ({ client, signal }: { client: QueryClient; signal?: AbortSignal }) => fetchSharedRead(client, base, signal) };
  const mount = () => {
    const reader = new QueryObserver(client, shared);
    return { reader, leave: [new QueryObserver(client, base).subscribe(() => undefined), reader.subscribe(() => undefined)] };
  };
  return { sent, client, mount };
}

test("a shared read whose request lost its last reader to a remount reads again instead of staying in flight", async () => {
  const { sent, client, mount } = sharedMe();
  try {
    const first = mount();
    await vi.waitFor(() => expect(sent.count).toBe(1));
    for (const unsubscribe of first.leave) unsubscribe();
    const second = mount();
    await vi.waitFor(() => expect(second.reader.getCurrentResult()).toMatchObject({ fetchStatus: "idle", status: "success", data: { id: "me" } }));
    for (const unsubscribe of second.leave) unsubscribe();
  } finally { vi.unstubAllGlobals(); client.clear(); }
});

test("a shared read whose readers all leave without a remount ends there instead of reading again", async () => {
  const { sent, client, mount } = sharedMe();
  try {
    const { leave } = mount();
    await vi.waitFor(() => expect(sent.count).toBe(1));
    for (const unsubscribe of leave) unsubscribe();
    // A read again would start a few promise hops after the abort: let them all run before counting.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(sent.count, "nobody waits for the read, so nothing asks again").toBe(1);
  } finally { vi.unstubAllGlobals(); client.clear(); }
});
