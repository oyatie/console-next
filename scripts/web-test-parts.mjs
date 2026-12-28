// SPDX-License-Identifier: LicenseRef-Proprietary
// Splits the Vitest files into parts of equal measured time; Vitest's own split goes by the hash of the name.
// Renew the table from the job logs of green runs: node scripts/web-test-parts.mjs <log>...
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { stripVTControlCharacters } from "node:util";
import { BaseSequencer } from "vitest/node";

const TABLE = new URL("./web-test-timings.json", import.meta.url);
const LISTED_S = 10;

/** The longest file first, each to the part with the least time so far. A file the table does not name counts as `rest`. */
export function splitByTime(files, count, table = JSON.parse(readFileSync(TABLE, "utf8"))) {
  const cost = file => table.files[file] ?? table.rest;
  const parts = Array.from({ length: count }, () => ({ seconds: 0, files: [] }));
  for (const file of files.toSorted((a, b) => cost(b) - cost(a) || (a < b ? -1 : 1))) {
    const part = parts.reduce((least, next) => next.seconds < least.seconds ? next : least);
    part.seconds += cost(file);
    part.files.push(file);
  }
  return parts;
}

export class EqualTimeParts extends BaseSequencer {
  async shard(specs) {
    const { root, shard } = this.ctx.config;
    const name = spec => path.relative(root, spec.moduleId).split(path.sep).join("/");
    const mine = new Set(splitByTime(specs.map(name), shard.count)[shard.index - 1].files);
    return specs.filter(spec => mine.has(name(spec)));
  }
}

/** The mean seconds of each file in the given job logs. */
export function tableFrom(logs) {
  const seen = new Map();
  for (const log of logs) for (const [, file, ms] of stripVTControlCharacters(log).matchAll(/✓ (\S+\.test\.tsx?) \(\d+ tests?[^)]*\) (\d+)ms/g)) {
    seen.set(file, [...seen.get(file) ?? [], ms / 1000]);
  }
  if (!seen.size) throw new Error("no Vitest results in these logs");
  const mean = values => values.reduce((a, b) => a + b) / values.length;
  const all = [...seen].map(([file, values]) => [file, mean(values)]);
  const short = all.filter(([, s]) => s < LISTED_S).map(([, s]) => s);
  return {
    rest: Number(mean(short).toFixed(1)),
    files: Object.fromEntries(all.filter(([, s]) => s >= LISTED_S).map(([file, s]) => [file, Math.round(s)]).sort(([a], [b]) => a < b ? -1 : 1)),
  };
}

if (import.meta.main) writeFileSync(TABLE, JSON.stringify(tableFrom(process.argv.slice(2).map(file => readFileSync(file, "utf8"))), null, 1) + "\n");
