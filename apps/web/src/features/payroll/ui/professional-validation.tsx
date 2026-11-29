// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { useServedCapability } from "../../../reference/authz/ui/use-documents-served";
import { Button } from "../../../ui/button/button-base";
import { ProfessionalValidationSheet } from "./professional-validation-sheet";

export function ProfessionalValidation({ run }: { run: string }) {
  const access = useQuery(myAccessQuery);
  const canReadEvidence = useServedCapability("documents");
  const [open, setOpen] = useState(false);

  if (
    !canReadEvidence ||
    !access.data ||
    accessRefusal(access.data, { domain: "pay", level: "edit", tenant: true }) !== null
  ) {
    return null;
  }
  return (
    <>
      <Button size="sm" variant="secondary" onClick={() => setOpen(true)}>
        {t("payrollReview.title")}
      </Button>
      {open && <ProfessionalValidationSheet run={run} onClose={() => setOpen(false)} />}
    </>
  );
}
