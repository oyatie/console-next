// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { configure, session } from "@console/api";
import { opening } from "../lib/opening";
import { queryDefaults } from "../lib/react/query-defaults";
import { openCard } from "../features/people/api/card-load";

const id = "00000000-0000-4000-8000-000000000001", card = `/api/v1/employees/${id}`;
const everyReader = [card, "/api/v1/employment-assignments"];
const opened = [...everyReader, `${card}/lifecycle-events`, "/api/v1/hr/exit-cases", "/api/v1/access/me"];
const manager = ["rrn", "personal-facts", "register-facts", "employment-facts", "contracts", "end-options"].map(read => `${card}/${read}`).concat("/api/v1/person-binding-reviews");

let asked: string[], faults: Record<string, number>, rights: { manage: boolean; bank: boolean }, client: QueryClient;
beforeEach(() => {
  asked = []; faults = {}; rights = { manage: true, bank: true };
  client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retryDelay: 0 } } });
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "u", org: "o", platform: false, roles: [] }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  vi.stubGlobal("fetch", vi.fn(async (request: Request) => {
    const path = new URL(request.url).pathname;
    asked.push(path);
    if ((faults[path] ?? 0) > 0) { faults[path]!--; return Response.json({ code: "unavailable" }, { status: 503 }); }
    if (path === "/api/v1/access/me") return Response.json({ is_ops: false, entries: [rights.manage && ["hr_basic", "edit"], rights.bank && ["bank", "view"]].flatMap(held => held ? [{ domain: held[0], level: held[1], enforcement: "ENFORCED", scope: { kind: "WORKPLACE" } }] : []) });
    return Response.json({});
  }));
});
afterEach(() => { client.clear(); session.set(null); opening.first = true; vi.unstubAllGlobals(); });
const idle = () => vi.waitFor(() => expect(client.isFetching()).toBe(0));

test("a console opened at the card asks for its first view once, and for nothing the reader has no right to", async () => {
  await openCard(client, id);
  await idle();
  expect(asked.toSorted()).toEqual([...opened, ...manager, `${card}/bank-account`].toSorted());

  for (const [held, more] of [[{ manage: false, bank: false }, []], [{ manage: false, bank: true }, [`${card}/bank-account`]], [{ manage: true, bank: false }, manager]] as const) {
    client.clear(); asked = []; rights = held;
    await openCard(client, id);
    await idle();
    expect(asked.toSorted()).toEqual([...opened, ...more].toSorted());
  }
});

test("a card opened from another page, or already drawn when the rights answer, asks for the rest itself", async () => {
  const drawn = openCard(client, id);
  opening.first = false;
  await drawn;
  await idle();
  expect(asked.toSorted()).toEqual(opened.toSorted());

  client.clear(); asked = [];
  await openCard(client, id);
  await idle();
  expect(asked.toSorted()).toEqual(everyReader.toSorted());
});

test("a fault is retried as the card would retry it", async () => {
  faults = { [`${card}/contracts`]: 1, [`${card}/rrn`]: 1 };
  await openCard(client, id);
  await idle();
  const times = (read: string) => asked.filter(path => path === `${card}/${read}`).length;
  expect([times("contracts"), times("rrn")]).toEqual([2, 1]);
});
