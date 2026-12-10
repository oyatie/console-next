#!/usr/bin/env node
// Count message/hint sites on each screen surface, including delegated shared components.
import { readFileSync, readdirSync } from "node:fs";
import { readRegistry } from "./standing-text-registry.mjs";
import { qualityRef } from "./quality/base.mjs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const CATEGORIES = ["FACT", "REFUSAL", "EMPTY", "LEGAL", "RECEIPT", "EXPLANATION"];
const props = new Set(["example", "hint", "basis", "note", "sub", "subtitle", "caption", "description"]);
export const inScope = (file) => file.endsWith(".tsx") && !/\/(shell|features\/structure|gallery)\/|\.(test|gallery)\.tsx$/.test(file);
export const filesIn = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? filesIn(`${dir}/${e.name}`) : `${dir}/${e.name}`);

// Count conservatively: facts, refusals and receipts share these surfaces too. A new explanation cannot hide
// behind a dynamic value or a different tone. Removing one block never grants room on another screen.
export function blocks(file, source) {
  const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let count = 0;
  const visit = (n) => {
    if (ts.isJsxElement(n) && ["p", "span", "Banner"].includes(n.openingElement.tagName.getText(ast))) count++;
    if (ts.isJsxAttribute(n) && props.has(n.name.getText(ast))) count++;
    if (ts.isJsxAttribute(n) && n.name.getText(ast) === "data-hint" && !["p", "span", "Banner"].includes(n.parent.parent.tagName.getText(ast))) count++;
    if (ts.isPropertyAssignment(n) && n.name.getText(ast) === "description" && !ts.isStringLiteral(n.initializer)) count++;
    ts.forEachChild(n, visit);
  };
  visit(ast);
  return count;
}

const resolve = (file, spec, sources) => {
  const stem = path.posix.normalize(path.posix.join(path.posix.dirname(file), spec));
  return [stem, `${stem}.tsx`, `${stem}.ts`, `${stem}/index.tsx`, `${stem}/index.ts`]
    .find((f) => Object.hasOwn(sources, f));
};
// The names taken tell which part of another screen's file is drawn; null takes it whole (namespace, `export *`, dynamic).
const importsOf = (file, source, sources, dynamicOnly = false) => {
  const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const imports = new Map();
  const named = (elements) => elements.filter((e) => !e.isTypeOnly).map((e) => (e.propertyName ?? e.name).text);
  const visit = (n) => {
    const spec = !dynamicOnly && ((ts.isImportDeclaration(n) && !n.importClause?.isTypeOnly) || (ts.isExportDeclaration(n) && !n.isTypeOnly)) ? n.moduleSpecifier
      : ts.isCallExpression(n) && n.expression.kind === ts.SyntaxKind.ImportKeyword ? n.arguments[0] : undefined;
    if (spec && ts.isStringLiteral(spec) && spec.text.startsWith(".")) {
      const filePath = resolve(file, spec.text, sources);
      if (filePath && !/\/(shell|features\/structure|gallery)\//.test(filePath)) {
        const clause = ts.isImportDeclaration(n) ? n.importClause : undefined;
        const names = clause && !(clause.namedBindings && ts.isNamespaceImport(clause.namedBindings))
          ? [...(clause.name ? ["default"] : []), ...named(clause.namedBindings?.elements ?? [])]
          : ts.isExportDeclaration(n) && n.exportClause && ts.isNamedExports(n.exportClause) ? named(n.exportClause.elements) : null;
        const had = imports.get(filePath);
        imports.set(filePath, had === null || names === null ? null : [...(had ?? []), ...names]);
      }
    }
    ts.forEachChild(n, visit);
  };
  visit(ast);
  return imports;
};

// Routes name their lazy export. Count that screen's own body and shared imports, not its sibling screens.
function screens(file, source, sources) {
  const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const locals = new Map();
  const roots = [];
  const collect = (n) => { if (ts.isVariableDeclaration(n) && n.initializer) locals.set(n.name.getText(ast), n.initializer); ts.forEachChild(n, collect); };
  collect(ast);
  const imports = (node, seen = new Set()) => {
    if (ts.isIdentifier(node) && locals.has(node.text) && !seen.has(node.text)) {
      seen.add(node.text); return imports(locals.get(node.text), seen);
    }
    if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword && ts.isStringLiteral(node.arguments[0])) {
      const root = resolve(file, node.arguments[0].text, sources); return root ? [root] : [];
    }
    const found = []; ts.forEachChild(node, (child) => { found.push(...imports(child, seen)); }); return found;
  };
  const visit = (n) => {
    if (ts.isCallExpression(n) && n.expression.getText(ast) === "lazyRouteComponent") {
      const name = n.arguments[1] && ts.isStringLiteral(n.arguments[1]) ? n.arguments[1].text : "default";
      for (const root of imports(n.arguments[0])) if (inScope(root)) roots.push([root, name]);
    }
    ts.forEachChild(n, visit);
  };
  visit(ast);
  return roots;
}

/** Only the named exports' code counts; a name it cannot place takes the whole file, or all but `except` (another screen). */
function screenBody(file, source, names, except) {
  const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const declarations = new Map();
  const reexports = new Map();
  const aliases = new Map();
  const types = new Set();
  const bound = new Set();
  for (const n of ast.statements) {
    if ((ts.isFunctionDeclaration(n) || ts.isClassDeclaration(n)) && n.name) declarations.set(n.name.text, n);
    if ((ts.isInterfaceDeclaration(n) || ts.isTypeAliasDeclaration(n) || ts.isEnumDeclaration(n))) types.add(n.name.text);
    if (ts.isVariableStatement(n)) for (const d of n.declarationList.declarations)
      if (d.initializer) declarations.set(d.name.getText(ast), d.initializer);
    const clause = ts.isImportDeclaration(n) ? n.importClause : undefined;
    if (clause?.name) bound.add(clause.name.text);
    if (clause?.namedBindings) for (const b of ts.isNamespaceImport(clause.namedBindings) ? [clause.namedBindings] : clause.namedBindings.elements) bound.add(b.name.text);
    if (ts.isExportDeclaration(n) && n.exportClause && ts.isNamedExports(n.exportClause))
      for (const e of n.exportClause.elements) if (n.moduleSpecifier) reexports.set(e.name.text, n); else if (e.propertyName) aliases.set(e.name.text, e.propertyName.text);
  }
  const local = (name) => aliases.get(name) ?? name;
  let wanted = [names].flat();
  if (!wanted.every((name) => reexports.has(name) || [declarations, bound, types].some((known) => known.has(local(name))))) {
    // Re-export barrels and default wrappers retain their whole import graph.
    if (!except) return source;
    wanted = [...declarations.keys()].filter((name) => !except.has(name));
  }
  const used = new Set();
  const seen = new Set();
  const parts = [];
  const add = (node) => {
    parts.push(node.getText(ast));
    const visit = (n) => {
      if (ts.isIdentifier(n)) {
        used.add(n.text);
        if (declarations.has(n.text) && !seen.has(n.text)) { seen.add(n.text); add(declarations.get(n.text)); }
      }
      ts.forEachChild(n, visit);
    };
    visit(node);
  };
  for (const name of wanted) {
    if (reexports.has(name)) parts.push(reexports.get(name).getText(ast));
    else if (types.has(local(name))) continue;
    else if (!declarations.has(local(name))) used.add(local(name));
    else if (!seen.has(local(name))) { seen.add(local(name)); add(declarations.get(local(name))); }
  }
  const imports = ast.statements.filter((n) => ts.isImportDeclaration(n) && n.importClause &&
    (used.has(n.importClause.name?.text) || n.importClause.namedBindings &&
      (ts.isNamespaceImport(n.importClause.namedBindings) ? used.has(n.importClause.namedBindings.name.text) : n.importClause.namedBindings.elements.some((e) => used.has(e.name.text)))));
  return imports.map((n) => n.getText(ast)).join("\n") + "\n" + parts.join("\n");
}

export function screenCounts(sources, newScreens = {}) {
  const roots = Object.entries(sources)
    .flatMap(([f, source]) => screens(f, source, sources));
  const standalone = Object.keys(newScreens).map((key) => key.split("#"));
  const boundaries = new Map();
  for (const [file, name] of standalone) boundaries.set(file, new Set([...(boundaries.get(file) ?? []), name]));
  for (const [file, name] of standalone) if (!roots.some(([f, n]) => f === file && n === name)) roots.push([file, name]);
  const counts = {};
  for (const [root, name] of roots) {
    const seen = new Set();
    const took = new Map();
    const follow = (file, source) =>
      [...importsOf(file, source, sources)].reduce((n, [f, names]) => n + (f !== root && boundaries.has(f) ? taken(f, names) : count(f)), 0);
    const count = (file, source = sources[file]) => {
      if (seen.has(file)) return 0;
      seen.add(file);
      return (inScope(file) ? blocks(file, source) : 0) + follow(file, source);
    };
    // Another screen's file counts for every export taken from it, each block once, never for that screen itself.
    const taken = (file, names) => {
      const [had, counted] = took.get(file) ?? [new Set(), 0];
      const fresh = (names ?? []).filter((n) => !boundaries.get(file).has(n) && !had.has(n));
      if (!fresh.length) return 0;
      fresh.forEach((n) => had.add(n));
      const body = screenBody(file, sources[file], [...had], boundaries.get(file));
      const own = inScope(file) ? blocks(file, body) : 0;
      took.set(file, [had, own]);
      return own - counted + follow(file, body);
    };
    counts[`${root}#${name}`] = count(root, screenBody(root, sources[root], name));
  }
  return Object.fromEntries(Object.entries(counts).sort(([a], [b]) => a.localeCompare(b)));
}

export function ratchet(now, baseline, previous = baseline, newScreens = {}) {
  const problems = [];
  for (const file of new Set([...Object.keys(now), ...Object.keys(baseline)])) {
    const count = now[file] ?? 0, pin = baseline[file] ?? 0;
    if (count > pin) problems.push(`${file}: ${count} standing blocks exceeds ${pin}`);
    if (count < pin) problems.push(`${file}: lower the standing-text baseline from ${pin} to ${count}`);
  }
  for (const [file, count] of Object.entries(baseline))
    if (count > (previous[file] ?? 0) && (Object.hasOwn(previous, file) || !Object.hasOwn(newScreens, file)))
      problems.push(`${file}: standing-text baseline may only go down`);
  for (const [file, counts] of Object.entries(newScreens)) {
    if (!counts || typeof counts !== "object" || Array.isArray(counts) || Object.keys(counts).length !== CATEGORIES.length ||
      !CATEGORIES.every((category) => Number.isSafeInteger(counts[category]) && counts[category] >= 0)) {
      problems.push(`${file}: new screen needs nonnegative integer counts for all six categories`);
      continue;
    }
    if (counts.EXPLANATION > 0) problems.push(`${file}: new screen cannot contain EXPLANATION`);
    if (Object.hasOwn(previous, file)) continue;
    if (Object.values(counts).reduce((sum, count) => sum + count, 0) !== baseline[file])
      problems.push(`${file}: new-screen category counts must sum to its standing-text pin`);
    if (!Object.hasOwn(now, file)) problems.push(`${file}: classified new screen is absent`);
  }
  return problems;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.chdir(ROOT);
  const sources = Object.fromEntries(filesIn("apps/web/src").filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f)).map((f) => [f, readFileSync(f, "utf8")]));
  const { baseline, newScreens } = readRegistry();
  const now = screenCounts(sources, newScreens);
  const previous = readRegistry(qualityRef(ROOT)).baseline;
  const problems = ratchet(now, baseline, previous, newScreens);
  if (problems.length) {
    console.error(`standing-text: ${problems.length} problem(s):\n${problems.join("\n")}`);
    process.exit(1);
  }
  console.log(`standing-text: ${Object.keys(now).length} screens, ${Object.values(now).reduce((sum, n) => sum + n, 0)} blocks; pins match, existing pins unchanged or lower`);
}
