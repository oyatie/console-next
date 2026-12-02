// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { CodeRef } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { CodePicker } from "../../../ui/code-picker/code-picker";
import { RefPick } from "./ref-pick";
import { useCodeSearch } from "./use-ref";
import "../../../app.css";

await loadCatalog("ko");
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });

/** The district of an address typed by hand, as the entity screens draw it: the pick is kept. */
export function District() {
  const [value, setValue] = useState<CodeRef | null>(null);
  return <RefPick listKey="admin_region" qualified label={t("capture.field.district")} required={false} value={value} onChange={setValue} />;
}

/** The tax office as the certificate section draws it: the form keeps only the picked code, written beside the field; the district follows it. */
export function Office() {
  const offices = useCodeSearch("tax_office");
  const [code, setCode] = useState<string | null>(null);
  return (
    <>
      <CodePicker label={t("entity.field.taxOffice")} required list={offices.list} query={offices.query} onQueryChange={offices.setQuery} options={offices.options} value={code} onChange={setCode} loading={offices.loading} />
      <output>{code}</output>
    </>
  );
}

createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><Office /><District /></QueryClientProvider>);
