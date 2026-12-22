// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { i18n, loadCatalog } from "@console/i18n";
import { EntityExits } from "./close-entity-exits";
import "../../../app.css";

await loadCatalog("en");
i18n.set("en");
const client = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });

createRoot(document.getElementById("root")!).render(
  <QueryClientProvider client={client}><main><EntityExits entityId="entity" count={2} /></main></QueryClientProvider>,
);
