// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useRouter } from "@tanstack/react-router";
import { i18n, t } from "@console/i18n";
import catalog from "@console/i18n/tenant-reference";
import { myAccessQuery } from "../../reference/authz/api";
import { accessRefusal } from "../../reference/authz/domain/access";
import { Button } from "../../ui/button/button";
import { SearchField } from "../../ui/search/search-field";
import { Sheet } from "../../ui/sheet/sheet";

type Copy = [title: string, introduction: string, ...instructions: string[], outcome: string];
const topics = catalog.guides as [key: string, path: string, ko: Copy, en: Copy][];
const normalize = (text: string) => text.trim().normalize().toLowerCase();

// Reading the guide never depends on a public origin or sends the search terms to support.
export function OperatorGuide({ onClose, onAsk }: { onClose: () => void; onAsk?: () => void }) {
  const [search, setSearch] = useState("");
  const [expanded, setExpanded] = useState<string>();
  const labels = catalog.headings[i18n.locale];
  const lang = i18n.locale === "ko" ? 2 : 3;
  const query = normalize(search);
  const access = useQuery(myAccessQuery);
  const { routesByPath } = useRouter();
  // The text is public, so a failed access read hides nothing; it only spares people topics they cannot use.
  const usable = (path: string) => {
    const need = routesByPath[path as keyof typeof routesByPath]?.options.staticData?.access;
    return !need || need === "signed-in" || access.isError || !!access.data && accessRefusal(access.data, need) === null;
  };
  const results = topics.filter(topic => usable(topic[1]) && normalize(topic[lang].join(" ")).includes(query));
  return <Sheet open dirty={false} title={labels.title} onClose={onClose} consequence={null}
    actions={onAsk && <Button onClick={onAsk}>{t("cases.title")}</Button>}>
    <div className="form">
      <SearchField label={labels.search} value={search} onChange={setSearch} />
      {results.length === 0 && <div role="status">{labels.empty}</div>}
      {results.map(topic => {
        const key = topic[0];
        const [title, introduction, ...body] = topic[lang];
        const steps = body.slice(0, -1);
        const open = expanded === key;
        return <section key={key} className="form">
          <Button aria-expanded={open} onClick={() => setExpanded(open ? undefined : key)}>{title}</Button>
          {open && <>
            <p>{introduction}</p>
            {steps.length > 0 && <ol>{steps.map(step => <li key={step}>{step}</li>)}</ol>}
            <p>{body.at(-1)}</p>
            <div><Link to={topic[1] as never} className="btn btn--sm" onClick={onClose}>{labels.open}</Link></div>
          </>}
        </section>;
      })}
    </div>
  </Sheet>;
}
