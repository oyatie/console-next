// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { Button } from "../../../ui/button/button-base";
import { OvertimeDecisionSheet } from "./overtime-decision-sheet";

export function OvertimeDecisions(props: { employee: string; initialDate: string }) {
  const access = useQuery(myAccessQuery);
  const [open, setOpen] = useState(false);
  if (!access.data || accessRefusal(access.data, { domain: "attendance", level: "approve" }) !== null) return null;
  return <>
    <Button size="sm" variant="secondary" onClick={() => setOpen(true)}>{t("attendance.overtime.decision.title")}</Button>
    {open && <OvertimeDecisionSheet {...props} onClose={() => setOpen(false)} />}
  </>;
}
