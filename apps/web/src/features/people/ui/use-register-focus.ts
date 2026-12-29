// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useRef, type RefObject } from "react";
import { unfocused } from "../../../lib/react/announce";
import type { RegisterForm } from "./use-register-form";

/** The first field (the name), once the fields under `body` are drawn and free: a page that is opening holds them. A field pressed meanwhile keeps the focus. */
export const focusFirstInput = (body: RefObject<HTMLElement | null>) => {
  const from = document.activeElement;
  const focus = () => {
    const input = body.current?.querySelector<HTMLElement>("input, select"), now = document.activeElement;
    const held = input?.closest("[inert]");
    if (now !== from && now !== document.body && (held || body.current?.contains(now))) return;
    if (held) requestAnimationFrame(focus);
    else input?.focus();
  };
  requestAnimationFrame(focus);
};

/** How long typing rests before the form takes the focus. */
const PAUSE = 500;

/**
 * Runs `focus` at once or, while keys are being pressed with nothing focused (a send holds the fields, or the shell the
 * whole page around `form` as it opens), once they pause: those keys are lost, and a field that took the focus among them
 * would keep the end of a name. Whoever put the focus somewhere meanwhile keeps it. Returns its cancel.
 */
function useWhenQuiet(form: RefObject<HTMLElement | null>) {
  const lostKey = useRef(-PAUSE);
  // The link that led to a page still opening keeps the focus until the page can take it; keys pressed on it are lost too.
  const from = useRef<Element | null>(null);
  const closed = useCallback(() => form.current?.closest("[inert]") != null, [form]);
  const idle = useCallback(() => unfocused() || document.activeElement === from.current, []);
  useEffect(() => {
    const onKey = () => { if (idle() || closed()) lostKey.current = performance.now(); };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, [idle, closed]);
  return useCallback((focus: () => void) => {
    from.current = closed() ? document.activeElement : null;
    let timer = 0;
    const land = () => {
      const wait = closed() ? 20 : lostKey.current + PAUSE - performance.now();
      if (wait > 0) timer = window.setTimeout(land, wait);
      else if (!timer || idle()) focus();
    };
    land();
    return () => clearTimeout(timer);
  }, [idle, closed]);
}

/**
 * Where the keyboard goes on a form that takes one person, or one row of a record, after another and whose fields are held
 * while one is sent. Each starts at the first field (the name), once the fields are free again. After a refusal the focus
 * goes back where the send came from (`sending` marks it), or to the first field where that is gone; after a lost answer
 * the fields stay held, so it goes to the check `within` the form.
 */
export function useRegisterFocus({ reg, turn, body }: Pick<RegisterForm, "turn" | "body"> & { reg: Pick<RegisterForm["reg"], "isSending" | "isChecking"> }, within?: RefObject<HTMLElement | null>) {
  const sentFrom = useRef<Element | null>(null);
  // The person whose fields have had the focus, given by the page or taken by whoever pressed a field first (`taken`).
  const begun = useRef(-1);
  const whenQuiet = useWhenQuiet(within ?? body);
  useEffect(() => {
    if (reg.isSending) return;
    return whenQuiet(() => {
      if (begun.current !== turn) {
        // A save that ends moves the focus only from where the press left it.
        const wentOn = begun.current >= 0 && !unfocused() && document.activeElement !== sentFrom.current;
        begun.current = turn;
        return wentOn ? undefined : focusFirstInput(body);
      }
      if (!unfocused()) return;
      if (reg.isChecking) (within?.current ?? document).querySelector<HTMLElement>('[role="alert"] .btn--primary')?.focus();
      else if (sentFrom.current instanceof HTMLElement && sentFrom.current.isConnected) sentFrom.current.focus();
      else focusFirstInput(body);
    });
  }, [reg.isSending, reg.isChecking, turn, body, within, whenQuiet]);
  // Asking for a lost answer finishes the first send, so what came back leads to where that one was sent from.
  const sending = () => void (reg.isChecking || (sentFrom.current = unfocused() ? null : document.activeElement));
  return { sending, taken: () => void (begun.current = turn), whenQuiet };
}
