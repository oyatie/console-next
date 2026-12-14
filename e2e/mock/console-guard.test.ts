// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { classifyConsoleError } from "../console-guard";

test("CSP console guard catches real Chromium, Firefox, and WebKit resource and eval blocks", () => {
  const mustFail = [
    // Chromium
    `Refused to load the image 'https://evil.example/a.png' because it violates the following Content Security Policy directive: "img-src 'self' data: blob:".`,
    `Refused to connect to 'https://evil.example/api' because it violates the following Content Security Policy directive: "connect-src 'self'".`,
    `Refused to execute inline script because it violates the following Content Security Policy directive: "script-src 'self'".`,
    `Refused to frame 'https://evil.example/' because it violates the following Content Security Policy directive: "frame-src 'none'".`,
    `Refused to evaluate a string as JavaScript because 'unsafe-eval' is not an allowed source of script in the following Content Security Policy directive: "script-src 'self'".`,
    `Refused to compile or instantiate WebAssembly module because neither 'wasm-unsafe-eval' nor 'unsafe-eval' is an allowed source of script in the following Content Security Policy directive: "script-src 'self'"`,
    // Firefox (typographic and straight quotes)
    `Content-Security-Policy: The page’s settings blocked the loading of a resource (img-src) at https://evil.example/a.png because it violates the following directive: “img-src 'self' data: blob:”`,
    `Content-Security-Policy: The page's settings blocked the loading of a resource at https://evil.example/api ("connect-src").`,
    `Content-Security-Policy: The page’s settings blocked an inline script (script-src-elem) from being executed because it violates the following directive: “script-src 'self'”`,
    // WebKit
    `Refused to load https://evil.example/a.png because it appears in neither the img-src directive nor the default-src directive of the Content Security Policy.`,
  ];
  for (const message of mustFail) {
    expect(classifyConsoleError(message), message).toContain("Content Security Policy violation in the console");
  }
});

test("CSP console guard ignores intentional react-aria inline style-src blocks across all three engines", () => {
  const mustPass = [
    // Chromium
    `Refused to apply inline style because it violates the following Content Security Policy directive: "style-src 'self'". Either the 'unsafe-inline' keyword, a hash, or a nonce is required to enable inline execution.`,
    // Firefox (typographic and straight quotes)
    `Content-Security-Policy: The page’s settings blocked an inline style (style-src-attr) from being applied because it violates the following directive: “style-src 'self'”`,
    `Content-Security-Policy: The page's settings blocked an inline style at https://console.example/ ("style-src").`,
    // WebKit
    `Refused to apply a stylesheet because its hash, its nonce, or 'unsafe-inline' does not appear in the style-src directive of the Content Security Policy.`,
  ];
  for (const message of mustPass) {
    expect(classifyConsoleError(message), message).toEqual([]);
  }
});
