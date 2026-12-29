// SPDX-License-Identifier: LicenseRef-Proprietary
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, test } from "vitest";
import { HEADER, checked, headerProblems } from "./check-license-headers.mjs";
import { gitFixtureEnvironment } from "./lib/git-fixture-environment.mjs";

test("a new source file with the header passes, after a shebang or in a CSS/SQL/HTML comment too", () => {
  expect(headerProblems("a.ts", `// ${HEADER}\nexport const x = 1;\n`)).toEqual([]);
  expect(headerProblems("b.sh", `#!/usr/bin/env bash\n# ${HEADER}\nset -eu\n`)).toEqual([]);
  expect(headerProblems("c.css", `/* ${HEADER} */\n.a{}\n`)).toEqual([]);
  expect(headerProblems("d.sql", `-- ${HEADER}\nselect 1;\n`)).toEqual([]);
  expect(headerProblems("e.html", `<!-- ${HEADER} -->\n<p>x</p>\n`)).toEqual([]);
});

test("a missing header, a late header and a foreign licence fail", () => {
  expect(headerProblems("apps/web/src/x.tsx", "export const X = () => null;\n")).toEqual([
    `apps/web/src/x.tsx: missing "${HEADER}" in the first 5 lines`,
  ]);
  const late = `${"\n".repeat(6)}// ${HEADER}\n`;
  expect(headerProblems("late.rs", late)).toHaveLength(1);
  expect(headerProblems("mit.mjs", "// SPDX-License-Identifier: MIT\nexport {};\n")[0]).toMatch(
    /^mit\.mjs: declares MIT; our files declare/,
  );
});

test("formats without comments and vendored third-party code are out of scope", () => {
  for (const f of ["package.json", "package-lock.json", "a.png", "README.md", "Cargo.lock"]) expect(checked(f)).toBe(false);
  for (const f of ["third-party/rust/vendor/x/src/lib.rs", "node_modules/a/index.js", "apps/web/dist/app.js"])
    expect(headerProblems(f, "no header\n")).toEqual([]);
});

test("this check and its test carry the header themselves", () => {
  for (const f of ["scripts/check-license-headers.mjs", "scripts/check-license-headers.test.ts"])
    expect(headerProblems(f, readFileSync(f, "utf8"))).toEqual([]);
});

// A base branch that moves on while a pull request's merge is tested leaves the two with two common ancestors.
test("new files are read also when the branch and its base have two common ancestors", () => {
  const root = realpathSync(mkdtempSync(path.join(tmpdir(), "license-headers-")));
  const env = gitFixtureEnvironment();
  const git = (...args: string[]) => execFileSync("git", ["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", ...args], { cwd: root, stdio: "pipe", env, encoding: "utf8" });
  const commit = (file: string, text: string) => { writeFileSync(path.join(root, file), text); git("add", "."); git("commit", "-m", `test: add ${file}`); };
  try {
    git("init", "-b", "dev");
    commit("a.md", "a\n");
    git("switch", "-c", "first");
    commit("b.md", "b\n");
    git("switch", "dev");
    commit("c.md", "c\n");
    git("switch", "-c", "topic");
    git("merge", "--no-ff", "-m", "test: take in the first branch", "first");
    commit("new.ts", "export {};\n");
    git("switch", "dev");
    git("merge", "--no-ff", "-m", "test: land the first branch", "first");
    git("switch", "topic");
    expect(git("merge-base", "--all", "HEAD", "dev").trim().split("\n")).toHaveLength(2);
    const result = spawnSync(process.execPath, [path.resolve("scripts/check-license-headers.mjs"), "dev"], { cwd: root, env, encoding: "utf8" });
    expect(result.stderr).toBe(`new.ts: missing "${HEADER}" in the first 5 lines\n`);
    expect(result.status).toBe(1);
  } finally { rmSync(root, { recursive: true, force: true }); }
});
