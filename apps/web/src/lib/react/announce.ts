import { useEffect } from "react";
import { t } from "@console/i18n";
import { useLocation, useRouter } from "@tanstack/react-router";

export type Speak = (message: string, source?: "route") => void;
let say: Speak | null = null;

/** Speaks a confirmation through the shell's single polite live region (ui/announcer.tsx). */
export const announce: Speak = (...args) => say?.(...args);

/** The shell's <Announcer> hands its setter here; the returned function unbinds it. */
export const bindAnnouncer = (fn: Speak) => {
  say = fn;
  return () => {
    if (say === fn) say = null;
  };
};

/** Calls `fn` at each key or pointer press the user makes, before the page handles it; the returned function stops. */
export const onUserInput = (fn: (event: Event) => void) => {
  document.addEventListener("keydown", fn, true);
  document.addEventListener("pointerdown", fn, true);
  return () => {
    document.removeEventListener("keydown", fn, true);
    document.removeEventListener("pointerdown", fn, true);
  };
};

/** Keeps an announced message only on the route pathname where it was issued; navigating to another pathname clears it. */
export const announcementForPathname = (entry: { text: string; pathname: string } | null, pathname: string) =>
  entry?.pathname === pathname ? entry.text : "";

/** Reads the rendered route pathname and the router instance for scoping live-region announcements. */
export const useAnnouncerRoute = () => ({
  pathname: useLocation({ select: (l) => l.pathname }),
  router: useRouter(),
});

/** Frames to wait for a closing dialog before giving up (about a second): never focus behind an open modal. */
const MAX_FRAMES = 60;

/** An open dialog that does not hold the target: when it unmounts, React Aria restores focus to its trigger. */
const dialogOutside = (el: HTMLElement | null) =>
  Array.from(document.querySelectorAll('[role="dialog"], [role="alertdialog"]')).some((d) => !el || !d.contains(el));

/**
 * Moves focus to a stable landmark (a heading with tabIndex -1) after a command changed the page
 * under the user: the control they used, or the dialog trigger React Aria restores to, may be gone.
 * The first id present in the page wins. It waits until no dialog outside the target is mounted, then
 * one more frame. An explicit return owns React Aria's cancelable restoration event, so a virtualized
 * collection cannot enqueue another focus move to a recycled trigger after the return has completed.
 * With no dialog this is two frames, as before. A target not in the page yet is waited for, up to MAX_FRAMES.
 * The user's next key or pointer action cancels a pending restore: it must not steal their new focus.
 */
const focusWhen = (allowed: () => boolean, ownsRestore: boolean, find: readonly string[] | (() => HTMLElement | null), { top = false, ...options }: FocusOptions & { top?: boolean } = {}) => {
  let quiet = 0;
  let frames = 0;
  let cancelled = false;
  const ownRestore = (event: Event) => {
    event.preventDefault();
    event.stopPropagation();
  };
  const stop = () => {
    cancelled = true;
    unlisten();
    document.removeEventListener("react-aria-focus-scope-restore", ownRestore, true);
  };
  const unlisten = onUserInput(stop);
  if (ownsRestore) document.addEventListener("react-aria-focus-scope-restore", ownRestore, true);
  const tick = () => {
    if (cancelled) return;
    const el = typeof find === "function" ? find() : find.map((id) => document.getElementById(id)).find((e) => e !== null) ?? null;
    // The page behind a modal can stay inert for some frames after the modal has gone, and nothing inert takes the focus.
    quiet = dialogOutside(el) || el?.closest("[inert], :disabled") ? 0 : quiet + 1;
    // Nothing to focus yet (the view that holds it is still rendering, e.g. a tab a navigation is opening): keep waiting.
    if (quiet >= 2 && el) {
      stop();
      if (allowed()) {
        if (/^H[1-6]$/.test(el.tagName)) {
          const source = document.activeElement;
          const keyboard = source?.matches(":focus-visible") && !source.hasAttribute("data-focus-managed");
          el.toggleAttribute("data-focus-managed", !keyboard);
        }
        el.focus(top ? { preventScroll: true } : options);
        if (top) (el.closest("section") ?? el).scrollIntoView({ block: "start" });
      }
      return;
    }
    if (++frames < MAX_FRAMES) requestAnimationFrame(tick);
    else stop();
  };
  requestAnimationFrame(tick);
  return stop;
};

/** `focusSoon` for a control without an id of its own. */
export const focusSoonAt = (find: readonly string[] | (() => HTMLElement | null)) => {
  const at = wentOnTo;
  return focusWhen(() => !at?.isConnected, true, find);
};
export const focusSoon = (...ids: string[]) => focusSoonAt(ids);

/** A jump button's move: the cursor goes to the section's heading and the section to the top of its view. */
export const jumpTo = (id: string) => focusWhen(() => true, true, () => {
  const section = document.getElementById(id);
  if (!section || section.hasAttribute("tabindex")) return section;
  const heading = section.querySelector<HTMLElement>(':is(h2, h3, h4)[tabindex="-1"]');
  if (!heading) section.tabIndex = -1;
  return heading ?? section;
}, { top: true });

/** What holds the focus without taking keys: a press on its empty part, or a move by the page, gave it the focus. */
const TAKES_NO_KEYS = 'body, main, section, h1, h2, h3, h4, div[tabindex="-1"]:not([role]), ' +
  '[role="group"], [role="region"], [role="dialog"], [role="alertdialog"], :disabled, [inert], [inert] *';

/** Whether nothing that takes keys has the focus. A browser lets go of a field that became inert only a frame later. */
export const unfocused = () => document.activeElement?.matches(TAKES_NO_KEYS) ?? true;

/** `focusSoon` for a move that comes later than the answer (a list read again, the next step drawn): only where nothing has the focus by then. */
export const focusIfLost = (...ids: string[]) => focusWhen(unfocused, true, ids);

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

/** The control that somebody went on to while a save was sent, for as long as that save's answer is handled. */
let wentOnTo: Element | null = null;

/**
 * Called as a save is sent; what it returns runs the answer, told whether somebody went on. A save that ends moves the
 * focus (`focusSoon`) only from where the press left it: someone already typing in another field would lose the rest of
 * the word. A field that goes away with the answer keeps nothing.
 */
export const watchFocus = () => {
  if (typeof document === "undefined") return (answer: (wentOn: boolean) => void) => answer(false);
  const from = document.activeElement;
  let acted = false;
  const unlisten = onUserInput(() => { acted = true; });
  return (answer: (wentOn: boolean) => void) => {
    unlisten();
    const now = document.activeElement;
    wentOnTo = acted && now !== from && !unfocused() ? now : null;
    try { answer(wentOnTo !== null); } finally { wentOnTo = null; }
  };
};

// The router remounts on locale changes; that must update the title without taking focus from the language picker.
let presented: { pathname: string; title: string } | undefined;
let focusedPath: string | undefined;

/** The rendered heading and identity own the tab title; search-state changes keep the user's current focus. */
export function useRoutePresentation(pathname: string, ready: boolean) {
  useEffect(() => {
    let frame = 0;
    let cancelFocus: (() => void) | undefined;
    // The shell accepts input before the route settles. That interaction owns focus on this pathname.
    const stopFocus = () => { focusedPath = pathname; cancelFocus?.(); };
    const update = () => {
      // While the page is hidden the tab names the product (IdleGuard), never the record behind.
      const { locked, asking } = document.documentElement.dataset;
      if (locked !== undefined || asking !== undefined) return;
      const heading = [...document.querySelectorAll<HTMLElement>("main h1, h1"), ...document.querySelectorAll<HTMLElement>("main .state__title")].find(el => !el.closest("[data-phase-pending], [hidden]"));
      const page = heading?.textContent?.trim();
      if (!heading || !page) return;
      if (focusedPath !== pathname) {
        focusedPath = pathname;
        if (!document.activeElement?.closest("[data-side-panel]")) {
          heading.id ||= "route-heading";
          heading.tabIndex = -1;
          // The heading marks where reading starts; the router owns where the page is. It takes focus frames after the
          // page shows (later still behind the phase band's hold), so scrolling to it would undo the reader's own scroll.
          cancelFocus = focusWhen(() => !document.activeElement?.closest("main"), false, [heading.id], { preventScroll: true });
        }
      }
      const scope = document.querySelector<HTMLElement>("[data-console-scope]")?.dataset.consoleScope;
      if (scope === "") return;
      const title = [page, scope, t("app.title.brand")].filter(Boolean).join(" · ");
      document.title = title;
      if (presented?.pathname !== pathname || presented.title !== title) {
        presented = { pathname, title };
        announce(title, "route");
      }
    };
    const schedule = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(update); };
    const observer = new MutationObserver(schedule);
    const unlisten = onUserInput(stopFocus);
    if (ready) {
      observer.observe(document.body, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["data-console-scope", "data-phase-pending", "hidden"] });
      schedule();
    }
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      cancelFocus?.();
      unlisten();
    };
  }, [pathname, ready]);
}
