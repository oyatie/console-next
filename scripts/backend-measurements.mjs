// SPDX-License-Identifier: LicenseRef-Proprietary
// Every load and timing test that ordinary runs leave out (`#[ignore = "...; kind=measurement"]`).
// They need a quiet machine and pass on one, so no review date fits; what keeps them honest is a
// limit in their own assertion, which this list repeats, and one command that runs them all:
//   DATABASE_URL=... node scripts/backend-measurements.mjs [test name...]
// It runs release builds one at a time and prints the figures. docs/architecture/enterprise-readiness.md
// says which database and secrets it needs, and holds the last figures.
import { spawnSync } from "node:child_process";
import { loadavg } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { stripRustCommentsAndStringLiterals } from "./check-executed-tests-cfg.mjs";

const hr = ["-p", "console-hr-adapter-postgres", "--test", "emp_create"];
const inbox = ["-p", "console-inbox-rest", "--test", "api"];
const app = ["-p", "console-app", "--features", "full,test-postgres", "--test", "payslip_capacity"];

export const MEASUREMENTS = {
  setup_cancellation_comparison_100: { target: hr, limit: "p99 < Duration::from_millis(500)" },
  setup_cancellation_comparison_1000: { target: hr, limit: "p99 < Duration::from_millis(500)" },
  enterprise_workforce_snapshot_and_live_progress: { target: hr, limit: "p99 < Duration::from_millis(500)" },
  zz_change_set_commit_time_per_line: { target: hr, limit: "largest_request <= Duration::from_secs(10)" },
  zz_bulk_lifecycle_time_per_person: { target: hr, limit: "largest_request <= Duration::from_secs(10)" },
  zz_bulk_exit_report_time_per_person: { target: hr, limit: "largest_request <= Duration::from_secs(10)" },
  enterprise_issued_payslip_opens: { target: inbox, limit: "p99 < Elapsed::from_millis(500)" },
  enterprise_api_pool_payslip_opens: { target: inbox, limit: "p99 < Elapsed::from_millis(500)" },
  enterprise_payslip_serving_capacity: { target: app, limit: "p99 < Duration::from_millis(500)" },
  enterprise_payslip_five_minute_window: { target: app, limit: "p99 < Duration::from_millis(500)" },
};

/** The code of a top-level function and of every function of its file that it calls. */
function reached(code, name, seen = new Set()) {
  if (seen.has(name)) return "";
  seen.add(name);
  const body = code.match(new RegExp(`^(?:pub(?:\\([^)]*\\))? )?(?:async )?fn ${name}\\b[\\s\\S]*?^\\}`, "m"))?.[0] ?? "";
  return body + [...body.matchAll(/\b([a-z_]\w*)\(/g)].map(([, callee]) => reached(code, callee, seen)).join("");
}

/** Whether a test is on the list and asserts, itself or through a helper of its file, the time limit it is listed with. */
export function hasItsLimit(source, name, listed = MEASUREMENTS) {
  const limit = Object.hasOwn(listed, name) && listed[name].limit;
  if (!limit || !/^\w+ <=? \w+::from_\w+\([\d_]+\)$/.test(limit)) return false;
  return reached(stripRustCommentsAndStringLiterals(source), name).replace(/\s+/g, "").includes(`assert!(${limit.replaceAll(" ", "")}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const names = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(MEASUREMENTS);
  const unknown = names.filter((name) => !Object.hasOwn(MEASUREMENTS, name));
  if (unknown.length || !process.env.DATABASE_URL) {
    console.error(unknown.length ? `not on the list: ${unknown.join(", ")}` : "DATABASE_URL is not set");
    process.exit(2);
  }
  const failed = names.filter((name) => {
    console.log(`\n== ${name}: ${MEASUREMENTS[name].limit} (load ${loadavg()[0].toFixed(1)})`);
    return spawnSync("cargo", ["nextest", "run", "--release", "--locked", ...MEASUREMENTS[name].target,
      "--run-ignored", "only", "--retries", "0", "--no-capture", "-E", `test(/(^|::)${name}$/)`], {
      cwd: path.resolve(import.meta.dirname, "../backend"), env: { ...process.env, SQLX_OFFLINE: "true" }, stdio: "inherit",
    }).status !== 0;
  });
  console.log(failed.length ? `\nfailed: ${failed.join(", ")}` : `\n${names.length} measurement(s) within their limits`);
  process.exitCode = failed.length ? 1 : 0;
}
