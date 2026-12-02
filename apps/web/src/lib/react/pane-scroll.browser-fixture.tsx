// SPDX-License-Identifier: LicenseRef-Proprietary
/* oxlint-disable react/jsx-no-literals -- Browser-only component fixture. */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { Button } from "../../ui/button/button";
import { PaneGrid } from "../../ui/pane-grid/pane-grid";
import "../../app.css";

await loadCatalog("ko");
// The console frame bounds the pane to the window, so a long record scrolls inside it.
for (const edge of ["--frame-top", "--frame-bottom"]) document.documentElement.style.setProperty(edge, "0px");

const root = createRootRoute({ component: () => <main><Outlet /></main> });
const screen = createRoute({
  getParentRoute: () => root,
  path: "/pane-scroll-test",
  validateSearch: (s: Record<string, unknown>): { sel?: string; note?: number } => ({ sel: typeof s.sel === "string" ? s.sel : undefined, note: typeof s.note === "number" ? s.note : undefined }),
  component: Screen,
});

/** Rows that open their record from the URL, as screens do: a record body far longer than the window. */
export function Screen() {
  const { sel, note } = screen.useSearch();
  const [renders, setRenders] = useState(0);
  // The app's own routes type `navigate`; this screen is not one, so it moves through the history the router follows.
  const open = (id?: string) => router.history.replace(id ? `${screen.fullPath}?sel=${id}` : screen.fullPath);
  return (
    <PaneGrid
      main={<>
        {["a", "b"].map(id => <Button key={id} onClick={() => open(id)}>{`Row ${id}`}</Button>)}
        <Button onClick={() => setRenders(renders + 1)}>Render</Button>
        <Button onClick={() => router.history.replace(`${screen.fullPath}?sel=${sel}&note=${(note ?? 0) + 1}`)}>Note</Button>
      </>}
      record={sel ? { id: sel, label: `Record ${sel}`, onClose: () => open(), children: <>{Array.from({ length: 200 }, (_, line) => <p key={line}>{`Line ${line + 1}`}</p>)}</> } : null}
    />
  );
}

// Restored the way the app's router restores scroll positions.
const router = createRouter({ routeTree: root.addChildren([screen]), scrollRestoration: true });
createRoot(document.getElementById("root")!).render(<RouterProvider router={router} />);
