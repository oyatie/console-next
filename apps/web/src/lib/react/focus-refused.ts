// SPDX-License-Identifier: LicenseRef-Proprietary
// Beside announce.ts, which the first page loads: only a command that was refused needs this.
import { focusWhen, unfocused } from "./announce";

/** What was pressed or typed in as a save is sent, if anything was. */
export const pressedNow = () => (typeof document === "undefined" || unfocused() ? null : (document.activeElement as HTMLElement));

const MARKED = ["input", "select", "textarea", "button"].flatMap((control) => [`${control}[aria-invalid="true"]`, `[data-invalid] ${control}`]).join(", ");

/**
 * A form takes no keys while it is sent, so a refusal finds the focus on nothing. It goes to the field the refusal marked,
 * else back to what was pressed, once the form takes keys again. A notice that takes the focus itself keeps it. A refusal
 * can also come before the browser has let go of the pressed button.
 */
export const focusRefused = (pressed: HTMLElement) => focusWhen(() => unfocused() || document.activeElement === pressed, false, () =>
  (pressed.closest('[role="dialog"], [role="alertdialog"]') ?? (pressed as HTMLButtonElement).form)?.querySelector<HTMLElement>(MARKED) ?? pressed);
