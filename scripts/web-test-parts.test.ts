// SPDX-License-Identifier: LicenseRef-Proprietary
import { execFileSync } from "node:child_process";
import path from "node:path";
import { load } from "js-yaml";
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import config from "../vitest.config";
import { EqualTimeParts, splitByTime, tableFrom } from "./web-test-parts.mjs";

const parts = (load(readFileSync(".github/workflows/ci.yml", "utf8")) as { jobs: { web: { strategy: { matrix: { include: { shard: number | string }[] } } } } })
  .jobs.web.strategy.matrix.include.map(row => row.shard).filter(shard => typeof shard === "number");
const files = execFileSync("git", ["ls-files", "-z"], { encoding: "utf8" }).split("\0")
  .filter(file => config.test!.include!.some(pattern => path.matchesGlob(file, pattern)));

test("CI's parts together run every test file once, and none has much more to do than the others", async () => {
  expect(config.test!.sequence!.sequencer).toBe(EqualTimeParts);
  const specs = files.map(file => ({ moduleId: path.resolve(file) }));
  const run = await Promise.all(parts.map(async index => {
    const sequencer = new EqualTimeParts({ config: { root: process.cwd(), shard: { index, count: parts.length } } } as never);
    return (await sequencer.shard(specs as never)).map(spec => path.relative(process.cwd(), spec.moduleId));
  }));
  expect(run.flat().sort()).toEqual(files.toSorted());
  const seconds = splitByTime(files, parts.length).map(part => part.seconds);
  expect(Math.max(...seconds)).toBeLessThan(1.05 * Math.min(...seconds));
});

test("a file nobody has measured still gets a part", () => {
  expect(splitByTime(["new", "long", "short"], 2, { rest: 1, files: { long: 30, short: 2 } }).map(part => part.files)).toEqual([["long"], ["short", "new"]]);
});

test("the table holds the mean of the long files and the mean of all the others", () => {
  const log = (long: number) => `2026-01-01T00:00:00Z  \x1b[32m✓\x1b[39m a/long.test.tsx \x1b[2m(\x1b[22m\x1b[2m3 tests\x1b[22m\x1b[2m)\x1b[22m\x1b[33m ${long}\x1b[2mms\x1b[22m\x1b[39m\n ✓ b.test.ts (1 test) 500ms\n ✓ c.test.ts (2 tests | 1 skipped) 1500ms\n`;
  expect(tableFrom([log(10_000), log(20_000)])).toEqual({ rest: 1, files: { "a/long.test.tsx": 15 } });
  expect(() => tableFrom(["nothing"])).toThrow("no Vitest results");
});
