// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadCatalog } from "@console/i18n";
import { Field, TextInput } from "../../../ui/field/field";
import type { Bank } from "../find";
import { BankPick } from "./bank-pick";
import "../../../app.css";

await loadCatalog("ko");
const asked = new URLSearchParams(location.search);
const stored = asked.get("stored");

/** The bank of an account as its forms draw it, with what the form would send written beside it. */
export function Account() {
  const [bank, setBank] = useState<Bank | null>(stored ? { bank_code: stored, bank_name: "Stored Bank" } : null);
  const [extra, setExtra] = useState<string | null>(null);
  return (
    <main className="card">
      <BankPick label="Bank" required value={bank} stored={asked.get("was") ?? undefined} onChange={(next) => { setBank(next); setExtra(null); }} extras={[{ value: "CASH", label: "In cash" }]} extra={extra} onExtra={(value) => { setExtra(value); setBank(null); }} />
      <Field label="Number" required>{(p) => <TextInput {...p} />}</Field>
      <output>{JSON.stringify({ bank, extra })}</output>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<QueryClientProvider client={new QueryClient()}><Account /></QueryClientProvider>);
