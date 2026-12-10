import { expect, type BrowserContext } from "@playwright/test";

/**
 * React's DOM-nesting errors (an <ol> inside a <p>, a <div> inside a <button>): the browser repairs the tree, so the
 * screen can look right while what is read and clicked is not what React rendered. React 19 words them "In HTML, X
 * cannot be a child/descendant of <Y>" and "<Y> cannot contain a nested X"; React 18 said validateDOMNesting.
 */
export const DOM_NESTING = /In HTML, .* cannot be a (?:child|descendant) of|cannot contain a nested|validateDOMNesting/;
/** Catches resource, script, eval, WebAssembly, image, connect, and frame CSP blocks; style-src drops of react-aria inline stylesheets are intentional (app.css). */
const CSP_BLOCKED_DIRECTIVES =
  "(?:default-src|script-src(?:-elem|-attr)?|img-src|connect-src|frame-src|frame-ancestors|font-src|object-src|worker-src|child-src|media-src|manifest-src|form-action|base-uri)";
const CSP_VIOLATION = new RegExp(
  `Refused to (?:load|connect|execute|frame|evaluate|compile).*Content Security Policy` +
    `|violates the following Content Security Policy directive: ["“'](?!style-src)` +
    `|Content-Security-Policy:.*(?:blocked|violat).*["“']${CSP_BLOCKED_DIRECTIVES}\\b`,
  "i",
);

/** Returns matching error reasons for a browser console error message (used by unit tests and guardConsole). */
export function classifyConsoleError(text: string): string[] {
  const reasons: string[] = [];
  if (DOM_NESTING.test(text)) reasons.push("React DOM-nesting error in the console");
  if (CSP_VIOLATION.test(text)) reasons.push("Content Security Policy violation in the console");
  return reasons;
}

/** Fails the running test (softly, so the walk still reports what follows) on each such console error in `context`. */
export function guardConsole(context: BrowserContext) {
  context.on("console", (m) => {
    if (m.type() !== "error") return;
    for (const reason of classifyConsoleError(m.text())) {
      expect.soft(m.text(), reason).toBe("");
    }
  });
}
