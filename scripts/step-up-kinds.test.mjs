// SPDX-License-Identifier: LicenseRef-Proprietary
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import test from "node:test";

// A signature the server asks for and no page can give, or one a page gives and no server code reads, is a command
// nobody can complete. Each side's own tests stay green, so the two sides are compared here, for a change to either.

/** The server asks for these and no page signs them yet. */
const NO_PAGE_SIGNS = ["EXIT_CONFIRM"];
/** Checked and used up with the command itself, with no `step_up_assertions` row to look up afterwards. */
const NOT_STORED = ["APPROVAL_DECISION", "POLL_VOTE", "PRIVACY_REQUEST", "PRIVACY_REQUEST_DECIDE"];

const ROOT = path.resolve(import.meta.dirname, "..");
/** The product source under `dir`: no test files, and no test module at the end of a file. */
const sources = (dir, wanted) => readdirSync(path.join(ROOT, dir), { recursive: true, encoding: "utf8" })
  .filter((file) => wanted.test(file) && !/(^|\/)(tests|test-support)\/|(^|[._/-])(tests?|gallery)\.(rs|tsx?)$|schema\.d\.ts$/.test(file))
  .map((file) => readFileSync(path.join(ROOT, dir, file), "utf8").split(/#\[cfg\(test\)\]\s*mod \w+ \{/)[0]);
const found = (texts, pattern) => [...new Set(texts.flatMap((text) => [...text.matchAll(pattern)].map((m) => m[1])))].sort();

const server = [...sources("backend/crates", /\.rs$/), ...sources("backend/app/src", /\.rs$/)];
const web = [...sources("apps/web/src", /\.tsx?$/), ...sources("packages/api/src", /\.ts$/)];
const wire = (variant) => variant.replace(/(?<=[a-z])(?=[A-Z])/g, "_").toUpperCase();

const checked = found(server, /MobileStepUpActionKind::([A-Z][a-z]\w+)/g).map(wire).sort();
const lookedUp = found(server, /\baction_kind\s*=\s*'([A-Z_]+)'/g);
const signed = found(web, /(?:assertBoundPasskey(?:Hash)?\(\s*|action_kind: )"([A-Z_]+)"/g);

test("every step-up the server checks can be signed on a page, and the other way round", () => {
  assert.deepEqual(checked.filter((kind) => !signed.includes(kind)), NO_PAGE_SIGNS);
  assert.deepEqual(signed.filter((kind) => !checked.includes(kind)), []);
});

test("every step-up the server looks up is one it records", () => {
  assert.notDeepEqual(lookedUp, []);
  assert.deepEqual(lookedUp.filter((kind) => !checked.includes(kind) || NOT_STORED.includes(kind)), []);
});
