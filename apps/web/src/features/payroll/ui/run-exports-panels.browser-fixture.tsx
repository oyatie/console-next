// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadCatalog } from "@console/i18n";
import type { PayrollBankTransferItem } from "../api";
import { BankTransferPreview } from "./run-exports-panels";
import "../../../app.css";

await loadCatalog("ko");
const items = Array.from({ length: 30 }, (_, i): PayrollBankTransferItem => ({
  line_id: `l${i}`, employee_id: `e${i}`, employee_name: `Person ${i}`, net_pay_won: 3_000_000, bank_account_registered: true,
  bank_name: "Synthetic Bank", account_last4: "4321", bank_code: "004", payment_memo: "2026-10", ...(i > 27 && { doubt: "NAME_DIFFERS" }),
}));

createRoot(document.getElementById("root")!).render(<QueryClientProvider client={new QueryClient()}>
  <main><BankTransferPreview batch={{
    run_id: "r1", attribution_month: "2026-10", pay_date: "2026-11-25", run_status: "APPROVED", currency: "KRW", batch_reference: "PAY-2026-10",
    transfer_count: 30, total_transfer_won: 90_000_000, excluded_count: 0, items, excluded: [],
  }} /></main>
</QueryClientProvider>);
