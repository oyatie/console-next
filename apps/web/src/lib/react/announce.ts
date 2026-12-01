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
export const onUserInput = (fn: () => void) => {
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
const focusWhen = (allowed: () => boolean, ownsRestore: boolean, ...ids: string[]) => {
  let quiet = 0;
  let frames = 0;
  let cancelled = false;
  const ownRestore = (event: Event) => {
    event.preventDefault();
    event.stopPropagation();
  };
  const stop = () => {
    cancelled = true;
    document.removeEventListener("pointerdown", stop, true);
    document.removeEventListener("keydown", stop, true);
    document.removeEventListener("react-aria-focus-scope-restore", ownRestore, true);
  };
  document.addEventListener("pointerdown", stop, true);
  document.addEventListener("keydown", stop, true);
  if (ownsRestore) document.addEventListener("react-aria-focus-scope-restore", ownRestore, true);
  const tick = () => {
    if (cancelled) return;
    const el = ids.map((id) => document.getElementById(id)).find((e) => e !== null) ?? null;
    quiet = dialogOutside(el) ? 0 : quiet + 1;
    // Nothing to focus yet (the view that holds it is still rendering, e.g. a tab a navigation is opening): keep waiting.
    if (quiet >= 2 && el) {
      stop();
      if (allowed()) {
        if (/^H[1-6]$/.test(el.tagName)) {
          const source = document.activeElement;
          const keyboard = source?.matches(":focus-visible") && !source.hasAttribute("data-focus-managed");
          el.toggleAttribute("data-focus-managed", !keyboard);
        }
        el.focus();
      }
      return;
    }
    if (++frames < MAX_FRAMES) requestAnimationFrame(tick);
    else stop();
  };
  requestAnimationFrame(tick);
  return stop;
};

export const focusSoon = (...ids: string[]) => focusWhen(() => true, true, ...ids);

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
      const heading = [...document.querySelectorAll<HTMLElement>("main h1, h1"), ...document.querySelectorAll<HTMLElement>("main .state__title")].find(el => !el.closest("[data-phase-pending], [hidden]"));
      const page = heading?.textContent?.trim();
      if (!heading || !page) return;
      if (focusedPath !== pathname) {
        focusedPath = pathname;
        if (!document.activeElement?.closest("[data-side-panel]")) {
          heading.id ||= "route-heading";
          heading.tabIndex = -1;
          cancelFocus = focusWhen(() => !document.activeElement?.closest("main"), false, heading.id);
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
    document.addEventListener("pointerdown", stopFocus, true);
    document.addEventListener("keydown", stopFocus, true);
    if (ready) {
      observer.observe(document.body, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["data-console-scope", "data-phase-pending", "hidden"] });
      schedule();
    }
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      cancelFocus?.();
      document.removeEventListener("pointerdown", stopFocus, true);
      document.removeEventListener("keydown", stopFocus, true);
    };
  }, [pathname, ready]);
}
