// SPDX-License-Identifier: LicenseRef-Proprietary
const PRINT_CLEANUP_FALLBACK_MS = 60_000;

/**
 * Prints a standalone HTML document from a hidden frame (without `sandbox`, so `'self'` styles and `print()` stay
 * permitted): only that document reaches paper, never the app's chrome or a clipped, scrolled sheet. Returns the
 * cleanup, which also runs after printing, on page hide, or after a fallback delay.
 */
export function printHtml(html: string): () => void {
  const from = window.document.activeElement;
  const frame = window.document.createElement("iframe");
  frame.className = "sr-only";
  frame.setAttribute("aria-hidden", "true");
  let cleaned = false;
  let fallbackTimer: ReturnType<typeof setTimeout> | null = null;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    if (fallbackTimer !== null) {
      clearTimeout(fallbackTimer);
      fallbackTimer = null;
    }
    window.removeEventListener("pagehide", cleanup);
    // The keyboard goes back to where printing was asked for.
    if (window.document.activeElement === frame && from instanceof HTMLElement) from.focus({ preventScroll: true });
    frame.remove();
  };
  window.addEventListener("pagehide", cleanup, { once: true });
  frame.onload = () => {
    const win = frame.contentWindow;
    win?.addEventListener("afterprint", cleanup, { once: true });
    win?.focus();
    win?.print();
    if (!cleaned) {
      fallbackTimer = setTimeout(cleanup, PRINT_CLEANUP_FALLBACK_MS);
    }
  };
  frame.srcdoc = html;
  window.document.body.append(frame);
  return cleanup;
}
