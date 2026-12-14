// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, type ComponentType, type LazyExoticComponent, type ReactNode } from "react";
import { screen } from "../lib/fonts";

type ShellProps = { children?: ReactNode; pending?: boolean };
type ShellComponent = ComponentType<ShellProps>;
type PackLoader = () => Promise<{ default: ShellComponent }>;

const consoleLoader: PackLoader = () =>
  import("../shell/console/shell").then(m => ({ default: m.ConsoleShell }));
export const ConsoleShellLazy: LazyExoticComponent<ShellComponent> = lazy(screen(consoleLoader));

export function loadPack(id?: string) {
  void id;
  return consoleLoader();
}
