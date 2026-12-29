// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider, QueryObserver } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { read } from "../query";
import { useCommand } from "./command";

test.each(["pending", "rejected"])("an applied command succeeds despite a %s success callback", async state => {
  const callback = Promise.withResolvers<void>();
  // The callback owns its rejection; the command must ignore its returned promise.
  void callback.promise.catch(() => undefined);
  const client = new QueryClient({ defaultOptions: { mutations: { retry: false } } });
  let command!: ReturnType<typeof useCommand<void, string>>;
  function Probe({ collect }: { collect: (value: typeof command) => void }) {
    collect(useCommand({ run: async () => "applied", onSuccess: () => callback.promise }));
    return null;
  }
  renderToStaticMarkup(<QueryClientProvider client={client}><Probe collect={value => { command = value; }} /></QueryClientProvider>);
  const done = command.mutateAsync();
  void done.catch(() => undefined);
  if (state === "rejected") callback.reject(new Error("destination unavailable"));
  try {
    await vi.waitFor(() => expect(client.getMutationCache().getAll()[0]!.state.status).toBe("success"));
    await expect(done).resolves.toBe("applied");
  } finally {
    callback.resolve();
    await done.catch(() => undefined);
    client.clear();
  }
});

test.each([[false, true], [true, false]])("a command that settles: %s hands its answer over before the menu is read again: %s", async (settle, before) => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const again = Promise.withResolvers<string>();
  let reads = 0;
  const menu = new QueryObserver(client, { ...read("/api/v1/onboarding/modules", async () => (reads++ ? again.promise : "first")), meta: { rail: true } });
  const off = menu.subscribe(() => {});
  await vi.waitFor(() => expect(menu.getCurrentResult().data).toBe("first"));
  const onSuccess = vi.fn();
  let command!: ReturnType<typeof useCommand<void, string>>;
  function Probe({ collect }: { collect: (value: typeof command) => void }) {
    collect(useCommand({ run: async () => "refused", invalidates: ["/api/v1/onboarding"], settle: () => settle, onSuccess }));
    return null;
  }
  renderToStaticMarkup(<QueryClientProvider client={client}><Probe collect={value => { command = value; }} /></QueryClientProvider>);
  const done = command.mutateAsync();
  await vi.waitFor(() => expect(reads).toBe(2));
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(onSuccess).toHaveBeenCalledTimes(before ? 1 : 0);
  again.resolve("again");
  await done;
  expect(onSuccess).toHaveBeenCalledTimes(1);
  off();
  client.clear();
});
