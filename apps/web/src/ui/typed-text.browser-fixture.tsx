// SPDX-License-Identifier: LicenseRef-Proprietary
/* oxlint-disable react/jsx-no-literals, react/only-export-components -- Browser-only component fixture. */
import { useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { loadCatalog } from "@console/i18n";
import { installDirtyTracker } from "../experience/dirty-guard";
import { Button, Form } from "./button/button";
import { DockSheet } from "./dock-sheet/dock-sheet";
import { FlexibleColumns } from "./flexible-columns/flexible-columns";
import { PaneGrid } from "./pane-grid/pane-grid";
import { Sheet } from "./sheet/sheet";
import "../app.css";

await loadCatalog("ko");
// The app shell installs the tracker when it mounts.
installDirtyTracker(document);
const place = new URLSearchParams(location.search).get("in");
const none = () => undefined;

/** One form whose fields are held in state, and a server answer (`window.answer`) that draws it again. */
function Entry() {
  const [draft, setDraft] = useState({ note: "", urgent: false, kind: "a" });
  const [answers, setAnswers] = useState(0);
  const [sent, setSent] = useState("");
  Object.assign(window, { answer: () => setAnswers(n => n + 1) });
  const send = () => setSent(JSON.stringify(draft));
  const fields = <>
    <input aria-label="Note" required value={draft.note} onChange={e => setDraft({ ...draft, note: e.target.value })} />
    <label><input type="checkbox" checked={draft.urgent} onChange={e => setDraft({ ...draft, urgent: e.target.checked })} />Urgent</label>
    <select aria-label="Kind" value={draft.kind} onChange={e => setDraft({ ...draft, kind: e.target.value })}><option>a</option><option>b</option></select>
    {/* Held by no state, so choosing in it draws nothing. */}
    <select aria-label="Undrawn"><option>a</option><option>b</option></select>
  </>;
  const rest = <><output aria-label="Answers">{answers}</output><output aria-label="Sent">{sent}</output></>;
  const save = <Button onClick={send}>Save</Button>;
  if (place === "form") return <><Form onSubmit={send}>{fields}<Button type="submit">Save</Button></Form>{rest}</>;
  const Box = place === "sheet" ? Sheet : place === "dock-sheet" ? DockSheet : null;
  return Box ? <Box open title="Entry" onClose={none} consequence={rest} actions={save}>{fields}</Box> : <form aria-label="Entry">{fields}{save}{rest}</form>;
}

const list = <label><input type="checkbox" />In the list</label>;
const inPane: Record<string, (entry: ReactNode) => ReactNode> = {
  "pane-grid": entry => <PaneGrid main={list} record={{ id: "a", label: "Record", onClose: none, children: entry }} />,
  "flexible-columns": entry => <FlexibleColumns list={list} record={{ id: "a", label: "Record", onClose: none, children: entry }} />,
};
createRoot(document.getElementById("root")!).render((inPane[place!] ?? (entry => entry))(<Entry />));
