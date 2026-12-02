// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { CodeRef } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { RefPick } from "./ref-pick";
import "../../../app.css";

await loadCatalog("ko");
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });

/** The district of an address typed by hand, as the entity screens draw it: the pick is kept. */
export function District() {
  const [value, setValue] = useState<CodeRef | null>(null);
  return <RefPick listKey="admin_region" qualified label={t("capture.field.district")} required={false} value={value} onChange={setValue} />;
}

createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><District /></QueryClientProvider>);
