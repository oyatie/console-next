#!/usr/bin/env node
// Source gate: the structure rules oxlint cannot express.
//   1. Imports: features never import other features; lib/ui/reference never import upward;
//      nothing imports routes/ (main.tsx excepted); packages never import apps.
//   2. Data layer: query keys are derived in lib/query.ts only (`queryKey`); no cache writes
//      (`setQueryData` / `setQueriesData`), except server-confirmed go-live phases and org decisions.
//   3. Placement: inside a slice only {api,present}.ts, api/*.ts, *.test.ts, domain/*.ts and ui/{*.tsx,use-*.ts,*.spec.ts,*.playwright.ts}.
//   4. Freshness loops (scripts/check-loops.mjs): no setInterval, refetchInterval or focus refetch.
//   5. Ratchet: every `max-lines` pin in oxlint.json equals the file's current count, so a shrink
//      forces the pin down in the same diff.
//   6. E2E tenants: every tenant slug literal in e2e/ is written once, so specs sharing one database never collide
//      (a second POST /api/platform/orgs of a slug is 409 slug_taken).
//   7. Versioned writes: a file that sends a request carrying `expected_updated_at` takes the version through
//      lib/record-versions (`pinned` / `versionToSend`), so a command read before this tab's own earlier write is not
//      refused against it (docs/design/concurrent-editing.md ME-6); a version read straight off the screen is refused.
//   8. Public tree: no tracked delivery directories or local machine paths; deliberate refusal fixtures need a reason.
//   9. Focus after a save: an answer (onSuccess, onError, onSettled) or an effect in a screen moves the focus only through
//      lib/react/announce (`focusSoon`, `focusIfLost`) or after asking (`unfocused`, `focusStays`), so whoever types on
//      elsewhere keeps the keyboard. FOCUS_ALLOW holds the effects that follow a press or an opening, each with its reason.
//  10. Opened version: a command's `run` never reads a record's version off the live read, which a colleague's change has
//      raised by the time of the save, so the server would see no conflict. It comes in the command's input, from the state
//      set at opening, or from lib/react/use-opened. VERSION_ALLOW holds the writes that carry nothing typed over an older
//      value, each with its reason. Seen in the `run` itself or a function of the same file it names; not seen where a live
//      version is handed to `mutate` or read in another file.
// BASELINE holds today's known violations. It may only shrink: an entry that no longer matches fails
// too, so a fix deletes its entry in the same diff.
import { mkdtempSync, readFileSync, readdirSync, statSync, existsSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import path from "node:path";
import ts from "typescript";
import { LOOP_ALLOW, loopProblems } from "./check-loops.mjs";
import { checkCsvCells } from "./check-csv-cells.mjs";

const APP = "apps/web/src";
// Go-live's authoritative phase answer must update both profile reads inside the command window.
const GO_LIVE = `${APP}/features/onboarding/ui/go-live.tsx`;
const ROOTS = [APP, "packages/api/src", "packages/i18n/src"];
const GENERATED = new Set(["packages/api/src/schema.d.ts"]);

const BASELINE = {
  // Deliberate refusal fixtures only, using the same file -> reason convention as LOOP_ALLOW.
  localPaths: {
    "scripts/check-hermetic.test.mjs": "Plants host dependencies to prove npm check rejects machine-local inputs.",
    "scripts/check-source.test.ts": "Plants machine paths to prove the public-tree gate refuses them.",
  },
  // from -> to
  imports: [
  ],
  // file -> count of /\bqueryKey\b/ outside lib/query.ts
  queryKey: {},
  // file -> count of .setQueryData( / .setQueriesData(
  cacheWrites: {},
  // today's slice files, from before the slice layout
  placement: [
    "apps/web/src/features/account/Account.tsx",
    "apps/web/src/features/home/Home.tsx",
    "apps/web/src/features/org/OrgChange.tsx",
    "apps/web/src/features/people/Accounts.tsx",
    "apps/web/src/features/people/People.tsx",
    "apps/web/src/features/platform/Tenants.tsx",
  ],
};

const FOCUS_ALLOW = {
  "features/access/ui/grants-page.tsx": "Returns to the button once the sheet it opened has closed; the sheet is modal.",
  "features/home/ui/worklist-table.tsx": "Follows the press that folds or unfolds a row.",
  "features/org-bulk/ui/stale-banner.tsx": "An alert read as it appears; only the gallery draws it.",
  "features/people/ui/grid-columns.tsx": "The panel that the press opened.",
  "features/people/ui/inline-field.tsx": "Returns to the value once its editor closed by a key.",
  "features/platform-requests/ui/requests.tsx": "Asks whether the control last used is gone, which the list keeps itself.",
  "features/structure/ui/name-box.tsx": "The name box that the press opened.",
};

const VERSION_ALLOW = {
  "features/access/ui/policy-simulation.tsx": "Writes nothing: a comparison counts only for the draft it was made on.",
  "features/entity/ui/record-founding.tsx": "Sends the record as it reads now with the one answer added; no older value is in the form.",
  "features/entity/ui/use-workplace-attach.ts": "Sends the record as it reads now with the one answer added; no older value is in the form.",
  "features/entity/ui/use-workplace-create.ts": "Sends the record as it reads now with the one answer added; no older value is in the form.",
  "features/import/ui/reconcile-rows.tsx": "A mark on the row on screen; nothing typed replaces what a colleague marked.",
  "features/inspections/ui/forms.tsx": "The page keeps the row it opened the form on and closes the form to saving once it has changed.",
  "features/onboarding/ui/terms.tsx": "Accepts the text on screen, by its hash.",
  "features/org/ui/use-refused.tsx": "One press on the change on screen; a landed or changed one is read again.",
  "features/people/ui/bank-account-field.tsx": "The acknowledgement counts only for the offer it was given on.",
  "features/people/ui/exit-settlement.tsx": "The figures are typed for the package on screen, which the server computes again.",
  "features/polls/ui/form.tsx": "The page keeps the poll it opened the form on.",
  "features/statutory/ui/filing-complete.tsx": "The page keeps the task it opened the form on and says when it has changed.",
};

const posix = (p) => p.split(path.sep).join("/");
const files = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const p = path.join(dir, name);
    if (statSync(p).isDirectory()) walk(p);
    else if (/\.(tsx?|mjs|css)$/.test(name) && !GENERATED.has(posix(p))) files.push(posix(p));
  }
};
ROOTS.forEach(walk);

const problems = [];
const seen = { imports: new Set(), queryKey: {}, cacheWrites: {}, placement: new Set(), loops: new Set(), focus: new Set(), version: new Set() };

// A relative product path such as features/home/ui is not an absolute home directory.
const LOCAL_PATH = /(?<![\w.-])(?:\/(?:Users\/[^/\s"'`<>\\]+\/|home\/(?!runner\/)[^/\s"'`<>\\]+\/|private\/tmp\/)|[Cc]:\\+Users\\+)/;
const tracked = spawnSync("git", ["ls-files", "-z"], { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
if (tracked.status !== 0) throw new Error(`cannot enumerate tracked files: ${tracked.stderr}`);
const localPaths = new Set();
for (const f of tracked.stdout.split("\0").filter(Boolean)) {
  if (/^(?:relay|lanes|docs\/lanes)\//.test(f))
    problems.push(`${f}: delivery evidence belongs outside the product repository`);
  if (!existsSync(f) || !statSync(f).isFile()) continue;
  const bytes = readFileSync(f);
  if (bytes.includes(0)) continue;
  bytes.toString("utf8").split("\n").forEach((line, i) => {
    if (!LOCAL_PATH.test(line)) return;
    // The pinned upstream controller mounts its in-container plugin directory here.
    if (f === "deploy/base/platform/rollouts.yaml" && /^- mountPath: \/home\/argo-rollouts\/plugin-bin$/.test(line.trim())) return;
    localPaths.add(f);
    if (!BASELINE.localPaths[f]?.trim()) problems.push(`${f}:${i + 1}: local machine path; keep delivery evidence outside the product repository`);
  });
}
for (const f of Object.keys(BASELINE.localPaths)) if (!localPaths.has(f)) problems.push(`stale baseline local-path fixture (delete it): ${f}`);

// Zone of a file: "features/<slice>", "reference/<slice>", "lib", "ui", "routes", ..., or "packages".
const zone = (f) => {
  if (f.startsWith("packages/")) return "packages";
  if (!f.startsWith(APP + "/")) return "other";
  const [top, slice] = f.slice(APP.length + 1).split("/");
  return top === "features" || top === "reference" ? `${top}/${slice}` : top;
};
const resolve = (from, spec) => {
  const base = posix(path.normalize(path.join(path.dirname(from), spec)));
  const hit = ["", ".ts", ".tsx", "/index.ts", "/index.tsx"].map((x) => base + x).find((c) => existsSync(c) && statSync(c).isFile());
  return hit ?? base;
};
const LOWER = new Set(["lib", "ui"]);
const UPPER = (z) => /^(features|routes|shell|auth|gallery)\b/.test(z) || z === "main.tsx";
const importRule = (from, to) => {
  const a = zone(from), b = zone(to);
  if (a === "packages" && to.startsWith("apps/")) return "packages never import apps";
  if (b === "routes" && a !== "routes" && a !== "main.tsx" && !to.endsWith("route-tree.gen.ts")) return "nothing imports routes/";
  // The identifiers screen shares the people privacy implementation (one RRN client, reveal and entry UI).
  const privacy = (from === `${APP}/features/identifiers/api.ts` && to === `${APP}/features/people/api/record.ts`)
    || (from === `${APP}/features/identifiers/ui/rrn-card.tsx` && to === `${APP}/features/people/ui/rrn-field.tsx`)
    // The import's web sheet draws a registration number with the card's mask, the one mask module.
    || (from === `${APP}/features/import/domain/sheet-entry.ts` && to === `${APP}/features/people/domain/card.ts`);
  const phaseProfile = from === GO_LIVE && to === `${APP}/features/account/api.ts`;
  if (a.startsWith("features/") && b.startsWith("features/") && a !== b && !privacy && !phaseProfile) return "features never import other features";
  if ((LOWER.has(a) || a.startsWith("reference/")) && UPPER(b)) return `${a} never imports upward`;
  return undefined;
};

const SLICE_FILE = /^(?:(?:api|present)\.ts|api\/[a-z0-9-]+\.ts|[a-z0-9-]+\.test\.ts|domain\/[a-z0-9/-]+(?:\.test)?\.ts|ui\/(?:[a-z0-9-]+(?:\.[a-z0-9-]+)*\.tsx|use-[a-z0-9-]+\.ts|[a-z0-9-]+(?:\.gallery)?\.module\.css|[a-z0-9-]+\.(?:test\.tsx?|spec\.ts|playwright\.ts)))$/;

/** The lines where an answer or an effect takes the focus without asking whether somebody went on. */
const focusTaken = (file, text) => {
  if (!/\.focus\(/.test(text)) return [];
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  const lines = [];
  const visit = (node, within) => {
    const answers = ts.isPropertyAssignment(node) && /^on(?:Success|Error|Settled)$/.test(node.name.getText(source));
    const effect = ts.isCallExpression(node) && /^use(?:Layout)?Effect$/.test(node.expression.getText(source));
    const holder = answers || effect ? node : within;
    if (holder && ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "focus"
      && !/\b(?:unfocused|focusStays|whenQuiet|activeElement)\b/.test(holder.getText(source)))
      lines.push(source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1);
    ts.forEachChild(node, (child) => visit(child, holder));
  };
  visit(source);
  return lines;
};

const VERSION = /^(?:(?:updated|recorded|generated)_at|updatedAt|(?:\w+_)?version|expectedVersion|revision)$/;
/** The lines where a command reads a version at the moment of saving instead of taking the one its form opened on. */
const liveVersions = (file, text) => {
  if (!/\buse(?:Command|Mutation|Save)\b/.test(text)) return [];
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  const names = (node, out = []) => {
    if (ts.isIdentifier(node)) out.push(node.text);
    else node.elements?.forEach((x) => x.name && names(x.name, out));
    return out;
  };
  // What was set at opening: a component's own state, a version held by useOpenedAt, or the change a decider was shown.
  const opened = new Set();
  // A `run` may name a function of the file.
  const functions = new Map();
  const collect = (node) => {
    if (ts.isFunctionDeclaration(node) && node.name) functions.set(node.name.text, node);
    if (ts.isVariableDeclaration(node) && node.initializer) functions.set(node.name.getText(source), node.initializer);
    if (ts.isVariableDeclaration(node) && node.initializer && ts.isCallExpression(node.initializer) && /^use(?:State|OpenedAt|ShownChange)$/.test(node.initializer.expression.getText(source))) names(node.name, []).forEach((x) => opened.add(x));
    ts.forEachChild(node, collect);
  };
  collect(source);
  const lines = [];
  const look = (node, known) => {
    const own = ts.isFunctionLike(node) ? new Set([...known, ...node.parameters.flatMap((p) => names(p.name))]) : known;
    const read = ts.isPropertyAccessExpression(node) && (VERSION.test(node.name.text) || (node.name.text === "at" && node.parent.expression !== node)) ? node.expression
      : ts.isVariableDeclaration(node) && ts.isObjectBindingPattern(node.name) && node.name.elements.some((x) => VERSION.test((x.propertyName ?? x.name).getText(source))) ? node.initializer
      : ts.isCallExpression(node) && node.expression.getText(source) === "readVersion" ? node.arguments[0] : undefined;
    if (read) {
      let root = read;
      while (root.expression) root = root.expression;
      if (!own.has(root.getText(source))) lines.push(source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1);
    }
    ts.forEachChild(node, (child) => look(child, own));
  };
  const visit = (node) => {
    if (ts.isCallExpression(node) && /^use(?:Command|Mutation|Save)$/.test(node.expression.getText(source)))
      for (const arg of node.arguments.filter(ts.isObjectLiteralExpression))
        for (const p of arg.properties) if (/^(?:run|verify|mutationFn)$/.test(p.name?.getText(source) ?? "")) look(functions.get((p.initializer ?? p.name).getText(source)) ?? p, opened);
    ts.forEachChild(node, visit);
  };
  visit(source);
  return [...new Set(lines)];
};

const count = (src, re) => src.match(re)?.length ?? 0;
for (const f of files) {
  const src = readFileSync(f, "utf8");
  if (/\bdata-route-preview\b|\broutePreview\b/.test(src) && !f.startsWith(`${APP}/gallery/`)
    && f !== `${APP}/lib/react/route-href.ts` && !/\.test\.tsx?$/.test(f))
    problems.push(`${f}: route previews belong only in gallery/`);
  for (const [, spec] of src.matchAll(/(?:\bfrom|\bimport)\s*\(?\s*["']([^"']+)["']/g)) {
    if (!spec.startsWith(".")) continue;
    const to = resolve(f, spec);
    const why = importRule(f, to);
    if (!why) continue;
    const key = `${f} -> ${to}`;
    seen.imports.add(key);
    if (!BASELINE.imports.includes(key)) problems.push(`${key}: ${why}`);
  }
  // Confirmed decisions land with their receipt; later invalidation must not move history rows.
  const decisionSeed = f === `${APP}/features/org/ui/change-decision.tsx` ? count(src, /qc\.setQueryData\(changeQuery\(d\.id\)\.queryKey, detail\)/g) : 0;
  const fixture = f.endsWith(".gallery.tsx");
  const keys = fixture || f === `${APP}/lib/query.ts` ? 0 : count(src, /\bqueryKey\b/g) - decisionSeed;
  if (keys) seen.queryKey[f] = keys;
  const writes = fixture ? 0 : count(src, /\.set(?:Query|Queries)Data\(/g) - (f === GO_LIVE ? 1 : 0) - decisionSeed;
  if (writes) seen.cacheWrites[f] = writes;
  const loops = loopProblems(f, src);
  if (loops.length) seen.loops.add(f);
  if (!Object.hasOwn(LOOP_ALLOW, f)) problems.push(...loops);
  if (f.startsWith(`${APP}/`) && !/\.test\.tsx?$/.test(f) && /\bapi\.(?:POST|PUT|PATCH|DELETE)\(/.test(src) && /\bexpected_updated_at\b/.test(src) && !/lib\/record-versions["']/.test(src))
    problems.push(`${f}: sends expected_updated_at without lib/record-versions (pinned / versionToSend)`);
  const z = zone(f);
  if (/^(features|reference|routes)\b/.test(z) && !/\.(?:test|spec)\.|\.gallery\.|\.browser-/.test(f)) {
    const taken = focusTaken(f, src), known = f.slice(APP.length + 1);
    if (taken.length) seen.focus.add(known);
    if (!Object.hasOwn(FOCUS_ALLOW, known)) problems.push(...taken.map((line) => `${f}:${line}: a save or an effect takes the focus from whoever went on; use focusSoon or focusIfLost (lib/react/announce)`));
  }
  if (/^(features|reference|routes)\b/.test(z) && !/\.(?:test|spec)\.|\.gallery\.|\.browser-/.test(f)) {
    const live = liveVersions(f, src), known = f.slice(APP.length + 1);
    if (live.length) seen.version.add(known);
    if (!Object.hasOwn(VERSION_ALLOW, known)) problems.push(...live.map((line) => `${f}:${line}: a command reads the version at the moment of saving, so a colleague's change is overwritten; send the one the form opened on (its input, its state, lib/react/use-opened)`));
  }
  if (/^(features|reference)\//.test(z)) {
    const inSlice = f.slice(APP.length + 1 + z.length + 1);
    if (!SLICE_FILE.test(inSlice)) {
      seen.placement.add(f);
      if (!BASELINE.placement.includes(f)) problems.push(`${f}: a slice holds only {api,present}.ts, api/*.ts, *.test.ts, domain/*.ts and ui/{kebab}.tsx|use-*.ts`);
    }
  }
}

for (const [kind, why] of [["queryKey", "query keys are derived in lib/query.ts"], ["cacheWrites", "no cache writes; commands invalidate"]]) {
  for (const f of new Set([...Object.keys(seen[kind]), ...Object.keys(BASELINE[kind])])) {
    const now = seen[kind][f] ?? 0, pin = BASELINE[kind][f] ?? 0;
    if (now !== pin) problems.push(`${f}: ${kind} ×${now}, baseline ×${pin} (${now > pin ? why : "lower the baseline"})`);
  }
}
for (const key of BASELINE.imports) if (!seen.imports.has(key)) problems.push(`stale baseline import (delete it): ${key}`);
for (const f of Object.keys(LOOP_ALLOW)) if (!seen.loops.has(f)) problems.push(`stale loop allow-list entry (delete it): ${f}`);
for (const f of Object.keys(FOCUS_ALLOW)) if (existsSync(`${APP}/${f}`) && !seen.focus.has(f)) problems.push(`stale focus allow-list entry (delete it): ${f}`);
for (const f of Object.keys(VERSION_ALLOW)) if (existsSync(`${APP}/${f}`) && !seen.version.has(f)) problems.push(`stale version allow-list entry (delete it): ${f}`);
for (const f of BASELINE.placement) if (!seen.placement.has(f)) problems.push(`stale baseline placement (delete it): ${f}`);

// max-lines pins: each literal path pinned in oxlint.json must sit at exactly its current count.
const pins = new Map();
for (const o of JSON.parse(readFileSync("oxlint.json", "utf8")).overrides ?? []) {
  const rule = o.rules?.["max-lines"];
  if (!Array.isArray(rule)) continue;
  for (const f of o.files) if (!/[*?[{]/.test(f)) pins.set(f, rule[1].max);
}
if (pins.size) {
  const missing = [...pins.keys()].filter((f) => !existsSync(f));
  missing.forEach((f) => problems.push(`${f}: max-lines pin for a missing file (move or delete the pin)`));
  const cfg = path.join(mkdtempSync(path.join(tmpdir(), "check-source-")), "count.json");
  writeFileSync(cfg, JSON.stringify({ plugins: [], categories: { correctness: "off" }, rules: { "max-lines": ["error", { max: 1, skipBlankLines: true, skipComments: true }] } }));
  const present = [...pins.keys()].filter((f) => existsSync(f));
  const out = spawnSync("node_modules/.bin/oxlint", ["-c", cfg, "-f", "unix", ...present], { encoding: "utf8" }).stdout;
  const counts = new Map([...out.matchAll(/^(.+?):\d+:\d+: File has too many lines \((\d+)\)/gm)].map(([, f, n]) => [posix(f), Number(n)]));
  for (const f of present) {
    const n = counts.get(f) ?? 1;
    if (n !== pins.get(f)) problems.push(`${f}: max-lines pin ${pins.get(f)} but the file counts ${n}; set the pin to ${n}${n <= 300 ? " (or delete it)" : ""}`);
  }
}

// E2E tenant slugs: `unique("x")`, a helper's slug among its first two arguments after `browser` (openTenant,
// tenantInSetup, world(browser, 2, "x"), …) and a `slug = "x"` default. Korean names never match the slug pattern.
// literal-only; a slug built at runtime is not seen.
const SLUG = /^[a-z0-9][a-z0-9-]*$/;
const slugSites = new Map();
const e2e = [];
const walkE2e = (dir) => readdirSync(dir).forEach((n) => (statSync(path.join(dir, n)).isDirectory() ? walkE2e(path.join(dir, n)) : /\.ts$/.test(n) && e2e.push(posix(path.join(dir, n)))));
walkE2e("e2e");
for (const f of e2e) {
  readFileSync(f, "utf8").split("\n").forEach((line, i) => {
    const found = [
      ...[...line.matchAll(/\bunique\("([^"]+)"\)|\bslug = "([^"]+)"/g)].map((m) => m[1] ?? m[2]),
      ...[...line.matchAll(/\b\w+\(browser,([^)]*)\)/g)].flatMap((m) => m[1].split(",").slice(0, 2).map((a) => a.trim().match(/^"([^"]+)"$/)?.[1] ?? "")),
    ];
    for (const slug of found.filter((x) => SLUG.test(x))) slugSites.set(slug, [...(slugSites.get(slug) ?? []), `${f}:${i + 1}`]);
  });
}
for (const [slug, sites] of slugSites) if (sites.length > 1) problems.push(`e2e tenant slug "${slug}" is written at ${sites.join(", ")}: give each its own slug (one database, one slug)`);

problems.push(...checkCsvCells());

if (problems.length) {
  console.error(`source: ${problems.length} problem(s):\n${problems.join("\n")}`);
  process.exit(1);
}
