// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { Button } from "../../../ui/button/button-base";

const OvertimeDecisionSheet = lazy(() => chunk(import("./overtime-decision-sheet")).then((m) => ({ default: m.OvertimeDecisionSheet })));

export function OvertimeDecisions(props: { employee: string; initialDate: string }) {
  const access = useQuery(myAccessQuery);
  const [open, setOpen] = useState(false);
  if (!access.data || accessRefusal(access.data, { domain: "attendance", level: "approve" }) !== null) return null;
  return <>
    <Button size="sm" variant="secondary" onClick={() => setOpen(true)}>{t("attendance.overtime.decision.title")}</Button>
    {open && (
      <Suspense fallback={null}>
        <OvertimeDecisionSheet {...props} onClose={() => setOpen(false)} />
      </Suspense>
    )}
  </>;
}
