import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import ts from "typescript";
import { afterAll, expect, test } from "vitest";
import { run } from "./check-ai-quality.mjs";
import { clones } from "./quality/clones.mjs";
import { patterns } from "./quality/patterns.mjs";
import { deadCode } from "./quality/dead-code.mjs";
import { ratchet, baselineGrowth } from "./quality/ratchet.mjs";
import { checkDependencyNotes } from "./check-deps.mjs";
import { dependencyProblems } from "./quality/dependencies.mjs";
import { generated } from "./quality/project.mjs";

const repo = path.resolve(import.meta.dirname, "..");
const dirs: string[] = [];
afterAll(() => dirs.forEach((d) => rmSync(d, { recursive: true, force: true })));
const put = (dir: string, file: string, text: string) => {
  mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
  writeFileSync(path.join(dir, file), text);
};

function fixture(files: Record<string, string>, initial: Record<string, string> = {}) {
  const root = mkdtempSync(path.join(repo, ".quality-"));
  dirs.push(root);
  for (const dir of ["apps/web/src", "packages/api/src", "packages/i18n/src", "e2e", "scripts/quality"]) mkdirSync(path.join(root, dir), { recursive: true });
  put(root, "tsconfig.json", JSON.stringify({ compilerOptions: { noLib: true, types: [], module: "ESNext", moduleResolution: "bundler" }, include: ["apps", "packages", "e2e"] }));
  put(root, "package.json", '{"name":"fixture","workspaces":["apps/*","packages/*"]}');
  put(root, "package-lock.json", '{"packages":{}}');
  put(root, "scripts/quality/dependency-verification.json", "{}");
  put(root, "docs/quality/dependency-register.json", '{"rows":[]}');
  put(root, "scripts/quality/baseline.json", "{}");
  put(root, "apps/web/src/main.tsx", "export {};\n");
  Object.entries(initial).forEach(([file, text]) => put(root, file, text));
  const git = (args: string[]) => {
    const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
    expect(r.status, r.stderr).toBe(0);
  };
  git(["init", "--quiet", "-b", "fixture-base"]);
  git(["add", "."]);
  git(["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "core.hooksPath=/dev/null", "commit", "--quiet", "-m", "test: create isolated quality fixture"]);
  Object.entries(files).forEach(([file, text]) => put(root, file, text));
  return root;
}

function parse(files: Record<string, string>) {
  const root = fixture(files);
  const paths = Object.keys(files).map((f) => path.join(root, f));
  const program = ts.createProgram(paths, { noLib: true, types: [], module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler });
  const sources = paths.map((f) => program.getSourceFile(f)!);
  const relative = (file: string) => path.relative(root, file);
  return { program, sources, checker: program.getTypeChecker(), relative };
}

/** Answering getSymbolAtLocation for a member name type-checks its receiver; record every identifier the gate asks about. */
function counted(checker: ts.TypeChecker) {
  const asked: string[] = [];
  const getSymbolAtLocation = (node: ts.Node) => {
    if (ts.isIdentifier(node)) {
      const parent = node.parent;
      const member = ts.isPropertyAccessExpression(parent) && parent.name === node || ts.isQualifiedName(parent) && parent.right === node ||
        ts.isBindingElement(parent) && parent.propertyName === node;
      asked.push(member ? `.${node.text}` : node.text);
    }
    return checker.getSymbolAtLocation(node);
  };
  return { asked, checker: new Proxy(checker, { get: (target, key) => key === "getSymbolAtLocation" ? getSymbolAtLocation : Reflect.get(target, key) }) };
}

const repeated = Array.from({ length: 14 }, (_, i) => `total += costs[${i}] * rates[${i}];`).join("\n");
test("clone control: copied token blocks fail; whitespace/comments do not hide them", () => {
  const found = clones([{ file: "a.ts", text: repeated }, { file: "b.ts", text: repeated.replaceAll(" += ", "/* copied */+=") }]);
  // The key is what baseline.json records: the digest of the copied block's tokens.
  expect(found).toEqual({ "clone:a.ts:b.ts:075cd52318439f6081ce": 1 });
  expect(ratchet(found, {})).toContainEqual(expect.stringContaining("new debt"));
  expect(clones([{ file: "a.ts", text: repeated }])).toEqual({});
  expect(clones([{ file: "a.ts", text: "x();" }, { file: "b.ts", text: "x();" }])).toEqual({});
  // A copy that starts mid-file is found by the rolling window and keyed like an aligned one.
  expect(clones([{ file: "a.ts", text: repeated }, { file: "b.ts", text: `let pad = 0;\n${repeated}` }])).toEqual(found);
  // Windows too short in lines to report still advance the rolling hash, so a long one-line call cannot hide a later copy.
  expect(clones([{ file: "a.ts", text: repeated }, { file: "b.ts", text: `call(${"1, ".repeat(60)}0);\n${repeated}` }])).toEqual(found);
  // Exactly 100 tokens: a copy needs its window to span 8 lines.
  const lines = (breaks: number) => Array.from({ length: 100 }, (_, i) => `${i && i <= breaks ? "\n" : " "}v${i}`).join("");
  expect(Object.keys(clones([{ file: "a.ts", text: lines(7) }, { file: "b.ts", text: lines(7) }]))).toHaveLength(1);
  expect(clones([{ file: "a.ts", text: lines(6) }, { file: "b.ts", text: lines(6) }])).toEqual({});
});

test.each([
  ["empty-catch", "apps/web/src/main.tsx", "try { write(); } catch (e) { /* hidden */ }"],
  ["todo", "apps/web/src/main.tsx", "// TODO: finish the save\nexport {};"],
  ["assertionless-test", "apps/web/src/rule.test.ts", 'test("does nothing", () => { rule(); });'],
  ["snapshot-only-logic", "apps/web/src/rule.test.ts", 'test.each([1])("logic", () => { expect(rule()).toMatchInlineSnapshot(); });'],
])("%s control refuses its planted example", (rule, file, text) => {
  const p = parse({ [file]: text });
  const found = patterns(p.sources, p.checker, p.relative);
  expect(Object.keys(found)).toContainEqual(expect.stringMatching(new RegExp(`^${rule}:`)));
  expect(ratchet(found, {})).not.toEqual([]);
});

test("handled catches, literal TODO text, behavioral and shared-helper assertions pass", () => {
  const p = parse({
    "apps/web/src/main.tsx": 'try { write(); } catch (e) { throw e; } const label = "TODO";',
    "apps/web/src/helper.ts": 'export function check(v) { expect(v).toBe(2); }',
    "apps/web/src/rule.test.ts": 'import { check } from "./helper"; test("helper", () => check(rule())); test("both", () => { expect(rule()).toMatchSnapshot(); expect(rule()).toBe(2); });',
    "apps/web/src/ui/view.test.tsx": 'test("render", () => expect(render()).toMatchSnapshot());',
    "e2e/view.spec.ts": 'test("visual", () => expect(page).toHaveScreenshot());',
  });
  expect(patterns(p.sources, p.checker, p.relative)).toEqual({});
});

test("registration/assertion aliases and named callbacks keep assertion controls effective", () => {
  const p = parse({
    "apps/web/src/alias.test.ts": 'import { test as scenario, expect as check } from "vitest"; function verifies() { check(2).toBe(2); } function empty() { calculate(); } scenario("good", verifies); scenario("bad", empty);',
    "apps/web/src/assert.test.ts": 'import scenario from "node:test"; import strict from "node:assert/strict"; scenario("assert", () => strict.equal(2, 2));',
  });
  const found = patterns(p.sources, p.checker, p.relative);
  expect(Object.keys(found)).toHaveLength(1);
  expect(Object.keys(found)[0]).toMatch(/^assertionless-test:apps\/web\/src\/alias.test.ts:/);
});

test("a test that asserts directly asks the type checker nothing; helper-only tests are still followed", () => {
  const p = parse({
    "apps/web/src/helper.ts": "export function check(v) { expect(v).toBe(2); } export function snap(v) { expect(v).toMatchSnapshot(); } export function noop() {}",
    "apps/web/src/rule.test.ts": [
      'import { check, snap, noop } from "./helper";',
      "const page = { wait() {} };",
      'test("direct", () => { page.wait(); expect(rule()).toBe(2); });',
      'test("helper", () => check(rule()));',
      'test("snapshot helper", () => snap(rule()));',
      'test("empty helper", () => noop());',
      // A direct snapshot does not settle the verdict: the helper's behavior assertion is still followed.
      'test("snapshot then helper", () => { expect(rule()).toMatchSnapshot(); check(rule()); });',
    ].join("\n"),
  });
  const { asked, checker } = counted(p.checker);
  const found = Object.keys(patterns(p.sources, checker, p.relative)).map((key) => key.split(":")[0]);
  expect(found.sort()).toEqual(["assertionless-test", "snapshot-only-logic"]);
  expect(asked).toEqual(expect.arrayContaining(["check", "snap", "noop"]));
  expect(asked).not.toContain(".wait");
  expect(asked).not.toContain(".toBe");
});

test("dead-file/export controls fail, live imports/re-exports/literal dynamic imports/globs pass", () => {
  const p = parse({
    "apps/web/src/main.tsx": 'import { value } from "./bridge"; value(); import("./lazy"); import.meta.glob("./*.gallery.tsx", { eager: true });',
    "apps/web/src/bridge.ts": 'export { value } from "./values";',
    "apps/web/src/values.ts": 'export function value() {} export const forgotten = 1;',
    "apps/web/src/lazy.ts": 'export {};',
    "apps/web/src/view.gallery.tsx": 'export default function View() {} export const order = 1;',
    "apps/web/src/orphan.ts": 'export const orphan = 2;',
  });
  expect(deadCode(p.sources, p.checker, p.relative, p.program.getSourceFiles())).toEqual({
    "unused-export:apps/web/src/values.ts:forgotten": 1,
    "dead-file:apps/web/src/orphan.ts": 1,
  });
});

test("lazy routes read their named export and still reject unused siblings and wrong names", () => {
  const p = parse({
    "apps/web/src/main.tsx": 'declare function screen(f: unknown): unknown; declare function lazyRouteComponent(f: unknown, name: string): unknown; const load = () => import("./page"); lazyRouteComponent(screen(load), "Page"); lazyRouteComponent(() => import("./wrong"), "Missing");',
    "apps/web/src/page.ts": 'export function Page() {} export function Unused() {}',
    "apps/web/src/wrong.ts": 'export function Other() {}',
  });
  expect(deadCode(p.sources, p.checker, p.relative, p.program.getSourceFiles())).toEqual({
    "unused-export:apps/web/src/page.ts:Unused": 1,
    "unused-export:apps/web/src/wrong.ts:Other": 1,
  });
});

test("member reads keep namespace, alias, nested-namespace and dynamic-import exports live; other members are never type-checked", () => {
  const p = parse({
    "apps/web/src/promise.d.ts": "interface Promise<T> { then<R>(done: (value: T) => R): Promise<R>; }",
    "apps/web/src/main.tsx": [
      'import * as values from "./values"; import * as bridge from "./bridge"; import { used } from "./values"; import { nested } from "./bridge";',
      'import * as gen from "./routes.gen";',
      "const box = { width: 1, used() {} };",
      "used(box.width, box.used(), values.viaNamespace, bridge.renamed, bridge.nested, nested.alsoNested, gen.aliasGen);",
      "const { width: wide } = box; enum Mode { On } const mode: Mode.On = Mode.On; used(wide, mode);",
      'import("./later").then((m) => used(m.viaThen));',
      'async function go() { const later = await import("./later"); const { viaBinding: bound } = await import("./later"); used(later.viaAwait, bound); }',
      "go();",
    ].join("\n"),
    "apps/web/src/values.ts": "export function used(...a: unknown[]) {} export const viaNamespace = 1; export const viaAlias = 2; export const unread = 3; export const viaGen = 10;",
    "apps/web/src/bridge.ts": 'export { viaAlias as renamed } from "./values"; export * as nested from "./deep";',
    // Generated files are not gate sources, but an alias declared in one still names its target.
    "apps/web/src/routes.gen.ts": 'export { viaGen as aliasGen } from "./values";',
    "apps/web/src/deep.ts": "export const viaNested = 4; export const alsoNested = 5;",
    "apps/web/src/later.ts": "export const viaThen = 6; export const viaAwait = 7; export const viaBinding = 9; export const notRead = 8;",
    "apps/web/src/orphan.ts": 'import * as values from "./values"; export const orphan = values.unread;',
  });
  const { asked, checker } = counted(p.checker);
  const sources = p.sources.filter((s) => !generated(s.fileName));
  expect(deadCode(sources, checker, p.relative, p.program.getSourceFiles())).toEqual({
    "unused-export:apps/web/src/values.ts:unread": 1,
    "unused-export:apps/web/src/later.ts:notRead": 1,
    "dead-file:apps/web/src/orphan.ts": 1,
  });
  // Members no export carries, exports another file already reads by name, and dead files' members never reach the checker.
  expect(asked.filter((name) => name.startsWith(".")).sort()).toEqual([".aliasGen", ".alsoNested", ".nested", ".renamed", ".viaAwait", ".viaBinding", ".viaNamespace", ".viaThen"]);
});

test("ratchet controls reject additions, extra occurrences, stale entries and baseline growth", () => {
  expect(ratchet({ x: 1 }, { x: 1 })).toEqual([]);
  expect(ratchet({ x: 2 }, { x: 1 })).toHaveLength(1);
  expect(ratchet({}, { x: 1 })).toHaveLength(1);
  expect(ratchet({ y: 1 }, { x: 1 })).toHaveLength(2);
  expect(ratchet({ x: 1 }, { x: -1 })).toHaveLength(1);
  expect(baselineGrowth({ x: 1 }, {})).toHaveLength(1);
  expect(baselineGrowth({ x: 2 }, { x: 1 })).toHaveLength(1);
  expect(baselineGrowth({}, { x: 1 })).toEqual([]);
});

const manifests = [{ file: "package.json", json: { dependencies: { example: "^1" } } }];
const verification = {
  "package.json:dependencies:example": { requirement: "^1", version: "1.2.3", registry: "https://registry.npmjs.org/example/1.2.3", checked: "2026-10-12", note: "docs/quality/dependencies/example.md" },
};
const lock = { packages: { "node_modules/example": { version: "1.2.3", integrity: "fixture-integrity" } } };
const noteText = "Reason: installed alternative evaluated\nProvenance: registry and upstream checked\nLicense: MIT reviewed\nSecurity: advisories reviewed";

test("dependency ratchet loads a large git-base register and checks lock-only changes", () => {
  const manifest = (version: string) => JSON.stringify({ devDependencies: { example: `^${version}` } });
  const pinned = (version: string, license = "MIT") => JSON.stringify({ packages: {
    "node_modules/example": { version, license, resolved: `https://registry.npmjs.org/example/-/example-${version}.tgz`, integrity: "sha512-Zml4dHVyZQ==" },
  } });
  const root = fixture({ "package.json": manifest("1.1.0"), "package-lock.json": pinned("1.1.0") }, {
    "package.json": manifest("1.0.0"), "package-lock.json": pinned("1.0.0"),
    "docs/quality/dependency-register.json": JSON.stringify({ evidence: "review evidence ".repeat(100_000), rows: [
      { kind: "npm", name: "example", direct: true, uses: [{ file: "package.json", layer: "test" }] },
    ] }),
  });
  expect(dependencyProblems(root, "fixture-base")).toEqual([]);
  put(root, "package.json", manifest("1.0.0"));
  put(root, "package-lock.json", pinned("2.0.0"));
  expect(dependencyProblems(root, "fixture-base")).toEqual([expect.stringContaining("needs a verification note")]);
  put(root, "package-lock.json", pinned("1.1.0", "GPL-3.0-only"));
  expect(dependencyProblems(root, "fixture-base")).toEqual([expect.stringContaining("needs a verification note")]);
});
test("dependency control: notes bind added/changed requirements to exact lock versions and review", () => {
  expect(checkDependencyNotes(manifests, {}, {}, lock, () => noteText)).toHaveLength(1);
  expect(checkDependencyNotes(manifests, {}, verification, lock, () => noteText)).toEqual([]);
  expect(checkDependencyNotes(manifests, {}, verification, lock, () => "unreviewed")).toHaveLength(1);
  expect(checkDependencyNotes(manifests, {}, verification, { packages: {} }, () => noteText)).toHaveLength(1);
  expect(checkDependencyNotes(manifests, { "package.json": { dependencies: { example: "^1" } } }, {}, lock, () => "")).toEqual([]);
  expect(checkDependencyNotes(manifests, { "package.json": { dependencies: { example: "^0" } } }, {}, lock, () => "")).toHaveLength(1);
});

test("retired-module control: held dead code passes, a held entry that is not current dead code fails, the list only shrinks", () => {
  const held = (...findings: string[]) => JSON.stringify({ reason: "fixture", findings });
  const root = fixture({
    "apps/web/src/retired/board.ts": "export const board = 1;",
    "apps/web/src/retired/record.ts": "export const record = 1;",
    "scripts/quality/retired-modules.json": held("dead-file:apps/web/src/retired/board.ts", "dead-file:apps/web/src/retired/record.ts"),
  }, {
    "apps/web/src/retired/board.ts": "export const board = 1;",
    "scripts/quality/retired-modules.json": held("dead-file:apps/web/src/retired/board.ts"),
  });
  const cli = () => run(["--root", root, "--base", "fixture-base"]);
  expect(cli().stderr).toContain(`dead-file:apps/web/src/retired/record.ts: scripts/quality/retired-modules.json must only shrink`);
  put(root, "scripts/quality/retired-modules.json", held("dead-file:apps/web/src/retired/board.ts"));
  expect(cli().stderr).toContain("dead-file:apps/web/src/retired/record.ts: now 1, baseline 0; new debt");
  rmSync(path.join(root, "apps/web/src/retired/record.ts"));
  expect(cli().status).toBe(0);
  put(root, "apps/web/src/main.tsx", 'import "./retired/board";\n');
  expect(cli().stderr).toContain("dead-file:apps/web/src/retired/board.ts: not a current dead-code finding");
  put(root, "apps/web/src/main.tsx", "try { write(); } catch {}\n");
  const report = JSON.parse(run(["--root", root, "--report"]).stdout) as Record<string, number>;
  const masking = Object.keys(report).find((key) => key.startsWith("empty-catch:"))!;
  put(root, "scripts/quality/retired-modules.json", held("dead-file:apps/web/src/retired/board.ts", masking));
  expect(cli().stderr).toContain(`${masking}: not a current dead-code finding`);
}, 20000);

test("CLI control: pass fixture → planted refusal → baseline laundering refusal → restored pass", () => {
  // The gate hands dead-code every program module: an export read only through an alias in an unscanned generated file stays live.
  const main = 'import "./values"; import * as gen from "./routes.gen"; void gen.aliasGen;\n';
  const root = fixture({
    "apps/web/src/main.tsx": main,
    "apps/web/src/values.ts": "export const viaGen = 1;",
    "apps/web/src/routes.gen.ts": 'export { viaGen as aliasGen } from "./values";',
  });
  const cli = (args: string[] = []) => run(["--root", root, "--base", "fixture-base", ...args]);
  expect(cli().status).toBe(0);
  put(root, "apps/web/src/main.tsx", "try { write(); } catch {}\n");
  const refused = cli();
  expect(refused.status).toBe(1);
  expect(refused.stderr).toContain("empty-catch:");
  const report = cli(["--report"]);
  expect(report.status).toBe(0);
  put(root, "scripts/quality/baseline.json", report.stdout);
  expect(cli().stderr).toContain("baseline must only shrink");
  put(root, "apps/web/src/main.tsx", main);
  put(root, "scripts/quality/baseline.json", "{}");
  expect(cli().status).toBe(0);
  expect(cli(["--base", "missing-ref"]).status).toBe(1);
  rmSync(path.join(root, "scripts/quality/baseline.json"));
  expect(cli().status).toBe(1);
}, 20000);
