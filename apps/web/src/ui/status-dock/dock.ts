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
  // Only a bar reaching down past the dock's foot lifts it. A bar higher up is pinned in #main, whose padding already
  // keeps it above the dock; lifting for it grew that padding, which raised the bar, which lifted the dock again. The
  // foot is where the dock rests, not where a lift has put it: measured lifted, a bar leaving a page that scrolls as a
  // document dragged the dock (and its receipt) after it off the top while the page grew under it.
  const foot = host.getBoundingClientRect().bottom + (parseFloat(host.style.getPropertyValue("--dock-clearance")) || 0);
  const clearance = Math.max(0, ...Array.from(bars, bar => {
    const rect = bar.getBoundingClientRect();
    // As far as the bar is high: the dock already rests above the frame's own foot (a phone's navigation).
    return rect.bottom >= foot && rect.top < innerHeight ? Math.min(innerHeight, rect.bottom) - rect.top : 0;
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
    // Measured again once a list has made room for what came: its bar then stands above the dock and lifts nothing.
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
