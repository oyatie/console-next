// SPDX-License-Identifier: LicenseRef-Proprietary
import { readdirSync, readFileSync } from "node:fs";
import ts from "typescript";
import { expect, test } from "vitest";

const sources = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry =>
  entry.isDirectory() ? sources(`${dir}/${entry.name}`) : /\.tsx?$/.test(entry.name) && !/\.(test|spec)\.tsx?$/.test(entry.name) ? [`${dir}/${entry.name}`] : []);

/** Every string, template piece and JSX text in `file` that holds the Command glyph; comments do not count. */
function commandGlyphs(file: string) {
  const ast = ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true, file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const found: string[] = [];
  const visit = (node: ts.Node) => {
    if ((ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateLiteralToken(node) || ts.isJsxText(node)) && node.text.includes("⌘")) found.push(`${file}: ${node.text.trim()}`);
    ts.forEachChild(node, visit);
  };
  visit(ast);
  return found;
}

// Every Command chord also takes Control, and Windows and Linux keyboards have no Command key: a cap or a copy that
// writes the glyph shows a key the person does not have. Caps take their text from modHint, which writes Ctrl there.
test("no key cap, key map entry or message writes the Command glyph; only modChord picks it", () => {
  const files = [...sources("apps/web/src"), ...sources("packages/i18n/src")].filter(file => file !== "apps/web/src/lib/pure/keys.ts");
  expect(files.flatMap(commandGlyphs)).toEqual([]);
});
