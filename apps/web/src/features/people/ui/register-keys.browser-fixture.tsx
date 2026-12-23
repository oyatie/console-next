// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { i18n, loadCatalog } from "@console/i18n";
import { EMPTY } from "../domain/register";
import { RegisterRun } from "./register-run-page";
import { RunTable } from "./register-run-table";
import { RegisterDesk } from "./register-desk";
import { RegisterSheet } from "./register-sheet";
import { useRegisterForm } from "./use-register-form";
import "../../../app.css";

const params = new URLSearchParams(location.search);
// ?lang=en draws the English catalog, whose words are the longer ones.
const lang = params.get("lang") === "en" ? "en" : "ko";
await loadCatalog(lang);
i18n.set(lang);
document.documentElement.lang = lang;
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
const which = params.get("case");
// The style is read from the page root, where the app's boot script puts the stored one.
if (params.get("look") === "console") document.documentElement.dataset.experience = "console";
const noop = () => {};
function Sheet() {
  return <RegisterSheet form={useRegisterForm({ onClose: noop, onOpen: noop, onRehire: noop })} />;
}
function Desk() {
  return <RegisterDesk form={useRegisterForm({ goesOn: true, onClose: noop, onOpen: noop, onRehire: noop })} onInvite={noop} />;
}
// The run's entry row before anyone is registered, the whole run page, the registration sheet as the roster opens it, and the page a desktop gives it.
export function Fixture() {
  if (which === "run") return <RegisterRun />;
  if (which === "desk") return <Desk />;
  return which === "table"
    ? <RunTable rows={[]} showAll={false} onShowAll={noop} d={EMPTY} set={noop} hireText="" onHire={noop} today="2026-11-19" places={[]} carried={() => false} invalid={new Set()} undoable={false} onUndo={noop} onSave={noop} />
    : <Sheet />;
}
const router = createRouter({ routeTree: createRootRoute({ component: Fixture }), history: createMemoryHistory({ initialEntries: ["/"] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
