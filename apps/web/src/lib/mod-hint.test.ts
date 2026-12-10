// SPDX-License-Identifier: LicenseRef-Proprietary
import { readdirSync, readFileSync } from "node:fs";
import ts from "typescript";
import { expect, test } from "vitest";

const KEYS = "apps/web/src/lib/pure/keys.ts";
const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry =>
  entry.isDirectory() ? sources(`${dir}/${entry.name}`) : /\.(tsx?|json|css)$/.test(entry.name) && !/\.(test|spec)\.tsx?$/.test(entry.name) ? [`${dir}/${entry.name}`] : []);
// JSX decodes character references, so the glyph can hide behind one in JSX text or an attribute.
const GLYPH = /⌘|&#(?:x0*2318|0*8984);/i;

/** Every string, template piece, JSX text, computed code point, JSON value and CSS rule in `file` that writes the Command glyph. */
function commandGlyphs(file: string, text = readFileSync(file, "utf8")): string[] {
  if (file.endsWith(".json")) return JSON.stringify(JSON.parse(text)).includes("⌘") ? [file] : [];
  if (file.endsWith(".css")) return /⌘|\\0*2318/i.test(text.replace(/\/\*[\s\S]*?\*\//g, "")) ? [file] : [];
  const ast = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const found: string[] = [];
  const visit = (node: ts.Node) => {
    if (file === KEYS && ts.isFunctionDeclaration(node) && node.name?.text === "modChord") return;
    if ((ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateLiteralToken(node) || ts.isJsxText(node)) && GLYPH.test(node.text)) found.push(`${file}: ${node.text.trim()}`);
    if (ts.isCallExpression(node) && /\.fromCodePoint$|\.fromCharCode$/.test(node.expression.getText(ast)) && node.arguments.some(a => ts.isNumericLiteral(a) && Number(a.text) === 0x2318)) found.push(`${file}: ${node.getText(ast)}`);
    ts.forEachChild(node, visit);
  };
  visit(ast);
  return found;
}

// Windows and Linux keyboards have no Command key, so a cap that writes the glyph names a key the person does not have.
test("no key cap, key map entry or message writes the Command glyph; only modChord picks it", () => {
  expect([...sources("apps/web/src"), ...sources("packages/i18n/src")].flatMap(file => commandGlyphs(file))).toEqual([]);
});

test("the guard finds the glyph as a character, an escape, an HTML reference or a computed code point, in JSON and CSS too, never in a comment", () => {
  const tsx = 'const a = <Kbd keys="&#x2318;K" />; const b = <span>&#8984;S</span>; const c = "\\u2318"; const d = String.fromCharCode(0x2318); // ⌘';
  expect(commandGlyphs("x.tsx", tsx)).toHaveLength(4);
  expect(commandGlyphs("x.json", '{ "a": "\\u2318K" }')).toHaveLength(1);
  expect(commandGlyphs("x.css", '.a::before { content: "\\2318"; } /* ⌘ */')).toHaveLength(1);
  expect(commandGlyphs("x.css", "/* ⌘ */ .a { color: red; }")).toEqual([]);
  // Only modChord itself may write it.
  expect(commandGlyphs(KEYS, 'export function modChord() { return "⌘"; } const map = { find: "⌘K" };')).toHaveLength(1);
});
