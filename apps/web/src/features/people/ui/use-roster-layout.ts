// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, useEffect, useState, type ComponentProps } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import type { RosterConsole } from "./roster-console";

type ScreenProps = ComponentProps<typeof RosterConsole>;
function layout(load: () => Promise<typeof RosterConsole>) {
  let screen: typeof RosterConsole | undefined;
  const preload = () => chunk(load).then(value => { screen = value; });
  const render = (props: ScreenProps) => screen && createElement(screen, props);
  return { preload, render, isLoaded: () => !!screen };
}

export const consoleRosterLayout = layout(() => import("./roster-console").then(m => m.RosterConsole));

/** The page being opened has fetched its table already (people-route); any other table is fetched when it is selected. */
export function useRosterLayout(selected: typeof consoleRosterLayout, screenProps: ScreenProps) {
  const [result, setResult] = useState<{ layout: typeof selected; error?: unknown }>();
  useEffect(() => {
    if (selected.isLoaded()) return;
    let current = true;
    void selected.preload().then(
      () => { if (current) setResult({ layout: selected }); },
      error => { if (current) setResult({ layout: selected, error }); },
    );
    return () => { current = false; };
  }, [selected]);
  if (result?.layout === selected && "error" in result) throw result.error;
  return selected.render(screenProps) ?? createElement(ReadSkeleton, { layout: "list" });
}
