// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, expect, test } from "vitest";
import { session } from "@console/api";
import { opening } from "../../lib/opening";
import { queryPath, type QueryClient } from "../../lib/query";
import { openCard } from "./api/card-load";

const card = "/api/v1/employees/{id}", account = `${card}/bank-account`;
const everyVisit = [card, "/api/v1/employment-assignments"];
const everyReader = [...everyVisit, `${card}/lifecycle-events`, "/api/v1/hr/exit-cases"];
const editor = [...["rrn", "personal-facts", "register-facts", "employment-facts", "contracts", "end-options"].map(read => `${card}/${read}`), "/api/v1/person-binding-reviews"];

const signIn = (platform: boolean) => session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "u", org: "o", platform, roles: [] }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
beforeEach(() => signIn(false));
afterEach(() => { session.set(null); opening.first = true; });

/** What one opening asks for, by a reader holding these lines; `meanwhile` happens before their access is answered. */
async function asked(held: [domain: string, level: string][], { is_ops = false, meanwhile = () => {} } = {}) {
  const paths: unknown[] = [], access = Promise.withResolvers<object>();
  const opened = openCard({
    prefetchQuery: (read: Parameters<typeof queryPath>[0]) => { paths.push(queryPath(read)); },
    ensureQueryData: () => access.promise,
  } as unknown as QueryClient, "one");
  meanwhile();
  access.resolve({ is_ops, entries: held.map(([domain, level]) => ({ domain, level, enforcement: "ENFORCED", scope: { kind: "WORKPLACE" } })) });
  await opened;
  return paths;
}

test("where the console opens at a card, its reader's rights decide what is asked for ahead", async () => {
  expect(await asked([])).toEqual(everyReader);
  expect(await asked([["hr_basic", "view"]])).toEqual(everyReader);
  expect(await asked([["bank", "view"]])).toEqual([...everyReader, account]);
  expect(await asked([["hr_basic", "edit"], ["bank", "view"]])).toEqual([...everyReader, account, ...editor]);
  expect(await asked([], { is_ops: true })).toEqual([...everyReader, account]);
});

test("a card opened from another page, already drawn, or read by no tenant account asks for itself", async () => {
  const rights: [string, string][] = [["hr_basic", "edit"], ["bank", "view"]];
  expect(await asked(rights, { meanwhile: () => { opening.first = false; } })).toEqual(everyReader);
  expect(await asked(rights)).toEqual(everyVisit);
  opening.first = true;
  signIn(true);
  expect(await asked(rights)).toEqual(everyVisit);
  session.set(null);
  expect(await asked(rights)).toEqual([]);
});
