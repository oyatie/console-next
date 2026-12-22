// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { OrgStructureNode } from "@console/api/pending";
import { t } from "@console/i18n";
import { freshOnOpen } from "../../../lib/query";
import { QueryState } from "../../../lib/react/query-state";
import { orgStructureRef } from "../../../reference/entity/api";
import { Card } from "../../../ui/card/card";
import { SearchField } from "../../../ui/search/search-field";
import { TreeView } from "../../../ui/tree/tree";
import s from "./department-chart.module.css";

function matching(nodes: OrgStructureNode[], query: string): OrgStructureNode[] {
  if (!query) return nodes;
  return nodes.flatMap(node => {
    if (node.name.toLowerCase().includes(query)) return [node];
    const children = matching(node.children, query);
    return children.length ? [{ ...node, children }] : [];
  });
}

function branches(nodes: OrgStructureNode[]): string[] {
  return nodes.flatMap(node => node.children.length ? [node.id, ...branches(node.children)] : []);
}

function Directory({ nodes }: { nodes: OrgStructureNode[] }) {
  const [search, setSearch] = useState("");
  const [selected, select] = useState<string>();
  const [expanded, expand] = useState<Set<string>>();
  const roots = matching(nodes, search.trim().toLowerCase());
  // Search narrows labels, never the server's authorized headcounts.
  const count = (node: OrgStructureNode) => t("structure.selection.people", { people: node.headcount });
  // The server names no ancestor outside the reader's grant.
  const label = (node: OrgStructureNode) => node.name || t("structure.department.outside");
  return (
    <Card look="flush" label={t("structure.tab.chart")}>
      <p className="muted">{t("structure.department.readOnly")}</p>
      <SearchField label={t("structure.department.find")} value={search} onChange={value => {
        setSearch(value);
        select(undefined);
        expand(undefined);
      }} />
      <TreeView
        label={t("structure.tab.chart")}
        roots={roots}
        childrenOf={node => node.children}
        textValue={node => label(node) + " " + count(node)}
        row={node => <><bdi className={s.name}>{label(node)}</bdi><span className={`${s.count} muted num`}>{count(node)}</span></>}
        selected={selected}
        onSelect={select}
        expanded={expanded ?? new Set(branches(roots))}
        onExpandedChange={expand}
        empty={search ? t("structure.find.none", { q: search }) : t("structure.department.empty")}
      />
    </Card>
  );
}

/** The current structural projection requires no entity, leader or timeline reads. */
export function DepartmentChart() {
  const q = freshOnOpen(useQuery({ ...orgStructureRef, refetchOnMount: "always", gcTime: 0 }));
  return <QueryState q={q}>{data => <Directory nodes={data.entities} />}</QueryState>;
}
