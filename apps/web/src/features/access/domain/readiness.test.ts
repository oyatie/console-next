import { expect, test } from "vitest";
import { accountFacts, readiness } from "./readiness";

const acct = (id: string, o: { active?: boolean; has_passkey?: boolean; employee_id?: string } = {}) => ({ id, name: id, active: o.active ?? true, has_passkey: o.has_passkey ?? true, employee_id: o.employee_id });
const ops = acct("ops");
const g = (account_id: string, enforcement: string, manages_access = false) => ({ account_id, enforcement, manages_access });
const ids = (facts: ReturnType<typeof accountFacts>) => Object.fromEntries(Object.entries(facts).map(([fact, list]) => [fact, typeof list === "number" ? list : list.map((a) => a.id)]));

test("accounts are told apart by what they lack; ops and closed accounts are never in a list", () => {
  const accounts = [ops, acct("granted", { has_passkey: false }), acct("ended"), acct("deleted"), acct("cook", { employee_id: "p1" }),
    acct("new", { employee_id: "p2", has_passkey: false }), acct("nobody"), acct("closed", { active: false })];
  const grants = [g("granted", "PREPARED"), g("ended", "ENDED"), g("deleted", "ROLE_INACTIVE")];
  expect(ids(accountFacts(accounts, grants, "ops"))).toEqual({
    before_sign_in: ["granted", "new"], grants_ended: ["ended", "deleted"], no_grant: ["nobody"], employees_without_role: 2,
  });
});

test("one live grant is enough; whoever had a role taken away stays named, employee or not", () => {
  const accounts = [ops, acct("both", { employee_id: "p1" }), acct("officer", { employee_id: "p2" })];
  const facts = ids(accountFacts(accounts, [g("both", "ENDED"), g("both", "SCHEDULED"), g("officer", "REVOKED")], "ops"));
  expect(facts).toEqual({ before_sign_in: [], grants_ended: ["officer"], no_grant: [], employees_without_role: 0 });
});

test("a person with two accounts counts once, by the one that signs in", () => {
  const facts = accountFacts([ops, acct("old", { employee_id: "p1", has_passkey: false }), acct("current", { employee_id: "p1" })], [g("old", "ENDED")], "ops");
  expect(ids(facts)).toEqual({ before_sign_in: [], grants_ended: [], no_grant: [], employees_without_role: 1 });
});

test("a second person who manages access clears the note; only ops gives the no-accounts note", () => {
  expect(readiness([ops, acct("kim")], [g("kim", "ENFORCED")], "ops")).toEqual(["ops_full", "only_ops_manages"]);
  expect(readiness([ops, acct("kim"), acct("closed", { active: false })], [g("kim", "ENFORCED", true)], "ops")).toEqual(["ops_full"]);
  expect(readiness([ops], [], "ops", 1)).toEqual(["ops_full", "no_accounts", "single_ops_holder"]);
});
