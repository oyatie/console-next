// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider, useLocation } from "@tanstack/react-router";
// oxlint-disable-next-line no-restricted-imports -- The harness signs its tab in; the app does that before any slice.
import { session } from "@console/api";
import { i18n, loadCatalog } from "@console/i18n";
import { handedRows } from "../../../lib/handed-rows";
import { bindAnnouncer } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import { EMPTY } from "../domain/register";
import { RegisterRun } from "./register-run-page";
import { RunTable } from "./register-run-table";
import { RegisterDesk } from "./register-desk";
import { RegisterSheet } from "./register-sheet";
import { RegisterToast } from "./register-toast";
import { useRegisterForm } from "./use-register-form";
import { receipts } from "./use-register-receipts";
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
// A signed-in tab carries the key of each request, by which a lost answer is looked up.
const signIn = (sub: string) => session.set({ access_token: `local.${btoa(JSON.stringify({ sub, org: "tenant" }))}.test`, token_type: "Bearer", refresh_expires_at: "2099-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
if (params.has("signed")) signIn("user");
// Someone else signing in to this tab, and what the shell would have said aloud, for the test to use.
const heard: string[] = [];
bindAnnouncer(message => void heard.push(message));
Object.assign(window, { signIn, heard });
const noop = () => {};
// What the form asked its route for, and where a link led, for the test to read.
const says = (what: string) => (id = "") => { document.documentElement.dataset[what] = id; };
function Sheet() {
  const [open, setOpen] = useState(true);
  // Closes the form and opens it again after somebody was registered.
  Object.assign(window, { reopen: () => {
    flushSync(() => setOpen(false));
    receipts.push({ id: "e0", name: "Person 0", number: "0", updatedAt: "2026-11-19T00:00:00Z", undoable: false });
    setOpen(true);
  } });
  return open && <OpenSheet />;
}
function OpenSheet() {
  return <RegisterSheet form={useRegisterForm({ onClose: says("closed"), onOpen: says("opened"), onRehire: says("rehired") })} />;
}
function Desk() {
  const [, setDrawn] = useState(0);
  // Draws the form again, as something it waited for does.
  Object.assign(window, { again: () => setDrawn(n => n + 1) });
  return <RegisterDesk form={useRegisterForm({ goesOn: true, onClose: says("closed"), onOpen: says("opened"), onRehire: says("rehired") })} onInvite={noop} />;
}
// The run's entry row before anyone is registered, the whole run page, the registration sheet as the roster opens it, and the page a desktop gives it.
export function Fixture() {
  // Where rows pasted into a form lead.
  const { pathname } = useLocation();
  if (pathname === "/people/import") return <pre>{handedRows()}</pre>;
  // The run left for the roster, where its last receipt stays, and the way back to it.
  if (which === "run") return pathname === "/people" ? <><Button onClick={() => router.history.back()}>{pathname}</Button><RegisterToast /></> : <RegisterRun />;
  if (which === "desk") return <Desk />;
  return which === "table"
    ? <RunTable rows={[]} folded={0} onShowAll={noop} d={EMPTY} set={noop} hireText="" onHire={noop} today="2026-11-19" places={["Assembly team 1", "Assembly team 2"].map(text => ({ id: text, text: `${text} · Example Precision Company › Seoul head office` }))} carried={() => false} invalid={new Set()} undoable={false} onUndo={noop} onSave={noop} />
    : <Sheet />;
}
const router = createRouter({ routeTree: createRootRoute({ component: Fixture }), history: createMemoryHistory({ initialEntries: ["/"] }) });
router.history.subscribe(() => says("at")(router.history.location.pathname));
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
