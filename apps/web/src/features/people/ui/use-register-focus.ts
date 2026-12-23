// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useRef, type RefObject } from "react";
import type { RegisterForm } from "./use-register-form";

/** The name field, once the fields under `body` are drawn and free: a page that is opening holds them, unless the focus went elsewhere meanwhile. */
export const focusFirstInput = (body: RefObject<HTMLElement | null>) => {
  const from = document.activeElement;
  const focus = () => {
    const input = body.current?.querySelector<HTMLElement>("input");
    if (!input?.closest("[inert]")) return input?.focus();
    if (document.activeElement === from || document.activeElement === document.body) requestAnimationFrame(focus);
  };
  requestAnimationFrame(focus);
};

/** How long typing rests before the form takes the focus. */
const PAUSE = 500;
/** Whether nothing holds the focus; a browser lets go of a field that became inert only a frame later. */
const unfocused = () => document.activeElement === document.body || document.activeElement?.closest("[inert]") != null;

/**
 * Runs `focus` at once or, while keys are being pressed with nothing focused (a send holds the fields), once they pause:
 * those keys are lost, and a field that took the focus among them would keep the end of a name. Whoever put the focus
 * somewhere meanwhile keeps it. Returns its cancel.
 */
function useWhenQuiet() {
  const lostKey = useRef(-PAUSE);
  useEffect(() => {
    const onKey = () => { if (unfocused()) lostKey.current = performance.now(); };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, []);
  return useCallback((focus: () => void) => {
    let timer = 0;
    const land = () => {
      const wait = lostKey.current + PAUSE - performance.now();
      if (wait > 0) timer = window.setTimeout(land, wait);
      else if (!timer || unfocused()) focus();
    };
    land();
    return () => clearTimeout(timer);
  }, []);
}

/**
 * Where the keyboard goes on a page that registers people, whose fields are held while one is sent. Each person starts at
 * the name, once the fields are free again. After a refusal the focus goes back where the send came from (`sending` marks
 * it), or to the name where that is gone; after a lost answer the fields stay held, so it goes to the check `within` the form.
 */
export function useRegisterFocus({ reg, turn, body }: RegisterForm, within?: RefObject<HTMLElement | null>) {
  const sentFrom = useRef<Element | null>(null);
  const begun = useRef(-1);
  const whenQuiet = useWhenQuiet();
  useEffect(() => {
    if (reg.isSending) return;
    return whenQuiet(() => {
      if (begun.current !== turn) {
        begun.current = turn;
        return focusFirstInput(body);
      }
      if (!unfocused()) return;
      if (reg.isChecking) (within?.current ?? document).querySelector<HTMLElement>('[role="alert"] .btn--primary')?.focus();
      else if (sentFrom.current instanceof HTMLElement && sentFrom.current.isConnected && sentFrom.current !== document.body) sentFrom.current.focus();
      else focusFirstInput(body);
    });
  }, [reg.isSending, reg.isChecking, turn, body, within, whenQuiet]);
  return { sending: () => void (sentFrom.current = document.activeElement), whenQuiet };
}
