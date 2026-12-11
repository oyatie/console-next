// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { get } from "../../../lib/query";
import { SettingsPattern } from "../../../ui/patterns/settings";

const CompanyDomainConsole = lazy(() =>
  chunk(import("./company-domain-console")).then((m) => ({ default: m.CompanyDomainConsole })),
);

export function CompanyDomainPage() {
  const me = useQuery({ ...get("/api/v1/users/me"), staleTime: 0 });
  return (
    <SettingsPattern
      q={me}
      head={{ title: t("account.domain.title") }}
      panel={
        me.data ? (
          <Suspense fallback={null}>
            <CompanyDomainConsole signInId={me.data.sign_in_id} ops={me.data.is_tenant_ops} />
          </Suspense>
        ) : null
      }
    />
  );
}
