// SPDX-License-Identifier: LicenseRef-Proprietary
import { globSync, readFileSync } from "node:fs";
import { chromium, firefox } from "@playwright/test";
import ts from "typescript";
import { afterEach, expect, test, vi } from "vitest";
import { browserEngine, browserTestOptimizeDeps } from "./browser-test";

afterEach(() => vi.unstubAllEnvs());

test.each([undefined, "0", "1"])("browser tests select the installed engine for E2E_XBROWSER=%s", value => {
  vi.stubEnv("E2E_XBROWSER", value);
  expect(browserEngine()).toBe(value === "1" ? firefox : chromium);
});

// With discovery off, a package left out is served unbundled: CommonJS breaks the page, and an ES module can run beside a prebundled copy of itself.
test("browser tests prebundle every package that code run in the page imports", () => {
  const imported = new Set<string>();
  for (const path of globSync("{apps/web,packages/*}/src/**/*.{ts,tsx}", { exclude: ["**/*.test.{ts,tsx}"] })) {
    const specifiers: string[] = [];
    // Type-only imports and module augmentations are erased; only what the page will request counts.
    const visit = (node: ts.Node): void => {
      if ((ts.isImportDeclaration(node) && !node.importClause?.isTypeOnly || ts.isExportDeclaration(node) && !node.isTypeOnly) && node.moduleSpecifier && ts.isStringLiteral(node.moduleSpecifier)) specifiers.push(node.moduleSpecifier.text);
      else if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword && node.arguments[0] && ts.isStringLiteral(node.arguments[0])) specifiers.push(node.arguments[0].text);
      ts.forEachChild(node, visit);
    };
    visit(ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest));
    // Test harnesses run in Node beside the page.
    if (specifiers.some(specifier => /^(?:node:|vite$|vitest$|@playwright\/)/.test(specifier))) continue;
    for (const specifier of specifiers) if (!/^(?:\.|\/|@console\/)/.test(specifier)) imported.add(specifier);
  }
  expect([...imported].filter(specifier => !browserTestOptimizeDeps.include!.includes(specifier)).sort()).toEqual([]);
});
