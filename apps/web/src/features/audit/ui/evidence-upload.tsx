// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button-base";
import { timestampedEvidenceCapability } from "../api";
import { OriginalEvidenceSheet } from "./original-evidence-sheet";

export function EvidenceUpload({ registered }: { registered: (id: string) => void }) {
  const capability = useQuery(timestampedEvidenceCapability);
  const [open, setOpen] = useState(false);
  if (!capability.data?.can_upload) return null;
  return (
    <>
      <Button onClick={() => setOpen(true)}>{t("audit.upload.title")}</Button>
      {open && <OriginalEvidenceSheet close={() => setOpen(false)} registered={registered} />}
    </>
  );
}
