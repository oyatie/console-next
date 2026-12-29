// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { authzApplies, authzQuery, granted, type Feature } from "../../../reference/authz/api";
import type { ChartNode } from "../domain/model";

/** What the toolbar asks of the view shown: step to a find result, fold every branch, open the inline add under a unit. */
export type ViewCommands = { find: (step: number) => void; fold: () => void; add: (parent: ChartNode) => void };

export function StructureAuthz({ children }: {
  children: (auth: { orgEdit: boolean; imports: { id: string; label: string; onAction: () => void }[] }) => ReactNode;
}) {
  const navigate = useNavigate();
  const authz = useQuery({ ...authzQuery, enabled: authzApplies() });
  const can = (f: Feature, scope?: "tenant") => authz.isPending || granted(authz.data?.capabilities, authz.isError)(f, scope);
  const orgEdit = can("org_change_draft") || can("org_change_apply");
  const imports = [
    // A sheet and a paste are setup batches: a company-wide right.
    ...(can("org_change_draft", "tenant") || can("org_change_apply", "tenant")
      ? [
          { id: "sheet", label: t("orgBulk.links.import"), onAction: () => void navigate({ to: "/org/import" }) },
          { id: "paste", label: t("orgBulk.links.paste"), onAction: () => void navigate({ to: "/org/paste" }) },
        ]
      : []),
    ...(orgEdit
      ? [
          { id: "edit", label: t("orgBulk.links.edit"), onAction: () => void navigate({ to: "/org/workplaces/edit" }) },
        ]
      : []),
    ...(can("employee_directory_manage", "tenant")
      ? [{ id: "roster", label: t("structure.import.roster"), onAction: () => void navigate({ to: "/people/import" }) }]
      : []),
  ];
  return <>{children({ orgEdit, imports })}</>;
}
