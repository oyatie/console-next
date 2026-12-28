// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, useEffect, useState, type ComponentType, type ReactNode } from "react";
import { useIsFetching } from "@tanstack/react-query";
import { ahead, chunk } from "../chunk-guard";
import { scheduleIdle } from "./idle-prefetch";

// One script at a time, in the order asked: what is pressed for meanwhile shares the line with one other.
let line = Promise.resolve();

/** Fetches `of` in an idle moment once nothing the page reads is under way, or as soon as a control is pointed at or focused. */
export function Ahead({ of }: { of: readonly (() => Promise<unknown>)[] }) {
  const quiet = useIsFetching() === 0;
  const [near, setNear] = useState(false);
  useEffect(() => {
    const at = (e: Event) => { if (e.target instanceof Element && e.target.closest("main :is(a, button, input, [role=gridcell])")) setNear(true); };
    document.addEventListener("pointerover", at);
    document.addEventListener("focusin", at);
    return () => {
      document.removeEventListener("pointerover", at);
      document.removeEventListener("focusin", at);
    };
  }, []);
  useEffect(() => {
    if (!quiet && !near) return;
    let gone = false;
    const go = () => { for (const load of of) line = line.then(() => (gone ? undefined : ahead(load))); };
    const cancel = near ? go() : scheduleIdle(go);
    return () => {
      gone = true;
      cancel?.();
    };
  }, [quiet, near, of]);
  return null;
}

/**
 * A pane or a sheet whose script comes by itself. Fetched ahead it is drawn with the press; pressed for sooner, `frame`
 * stands in its place until it is there. Suspense would keep the frame up for 300 ms, however soon the script came.
 */
export function part<P extends object>(load: () => Promise<ComponentType<P>>) {
  let ready: ComponentType<P> | undefined;
  const get = () => load().then((it) => void (ready = it));
  function Part({ frame, ...props }: P & { frame: ReactNode }) {
    const [, setArrived] = useState(false);
    const Ready = ready;
    useEffect(() => {
      if (Ready) return;
      let gone = false;
      chunk(get()).then(() => gone || setArrived(true), (e: unknown) => gone || setArrived(() => { throw e; }));
      return () => { gone = true; };
    }, [Ready]);
    return Ready ? createElement(Ready, props as unknown as P) : frame;
  }
  return Object.assign(Part, { ahead: () => ahead(get) });
}
