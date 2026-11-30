// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, type RefObject } from "react";
import s from "./status-dock.module.css";

let host: HTMLDivElement | null = null;
let users = 0;
const bars = new Set<HTMLElement>();
let observer: ResizeObserver | undefined;

function reserveSpace() {
  if (host) document.documentElement.style.setProperty("--status-dock-space", `${innerHeight - host.getBoundingClientRect().top}px`);
}

function clearActions() {
  if (!host) return;
  // Only a bar the dock would cover where it rests lifts it. A bar pinned in #main sits above that place once #main's
  // padding holds the dock as it is now (so that comes first); lifting for it grew the padding, raised the bar and
  // lifted the dock again. The resting place leaves out the current lift, so no verdict depends on the one before it.
  reserveSpace();
  const foot = host.getBoundingClientRect().bottom + (parseFloat(host.style.getPropertyValue("--dock-clearance")) || 0);
  const top = foot - host.scrollHeight;
  const clearance = Math.max(0, ...Array.from(bars, bar => {
    const rect = bar.getBoundingClientRect();
    return rect.bottom > top && rect.top < foot ? innerHeight - rect.top : 0;
  }));
  host.style.setProperty("--dock-clearance", `${clearance}px`);
  reserveSpace();
}

export function mountDock(target: HTMLDivElement) {
  if (!host) {
    host = document.createElement("div");
    host.className = s.dock!;
    host.dataset.statusDock = "";
    document.body.append(host);
    // A receipt arriving or leaving changes what the dock covers.
    observer = new ResizeObserver(clearActions);
    observer.observe(host);
    window.addEventListener("resize", clearActions);
    document.addEventListener("scroll", clearActions, true);
    clearActions();
  }
  users++;
  host.append(target);
  return () => {
    target.remove();
    if (--users) return;
    host?.remove();
    host = null;
    observer?.disconnect();
    observer = undefined;
    document.documentElement.style.removeProperty("--status-dock-space");
    window.removeEventListener("resize", clearActions);
    document.removeEventListener("scroll", clearActions, true);
  };
}

/** Reserve the visible part of sticky actions, including wrapped phone layouts. */
export function useDockClearance(ref: RefObject<HTMLElement | null>, sticky?: boolean) {
  useLayoutEffect(() => {
    const bar = ref.current;
    if (!sticky || !bar) return;
    bars.add(bar);
    const observer = new ResizeObserver(clearActions);
    observer.observe(bar);
    clearActions();
    return () => { observer.disconnect(); bars.delete(bar); clearActions(); };
  }, [ref, sticky]);
}
