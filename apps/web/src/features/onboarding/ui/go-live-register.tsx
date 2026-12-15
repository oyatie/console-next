// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { RegisterHost } from "../../entity/ui/workplace-attach-sheet";
import type { GoLiveRecord } from "../domain/rail";

/** A legal entity's missing registration, entered here: the form opens over the go-live list, which it returns to. */
export function RegisterInPlace({ r, fix }: { r: GoLiveRecord; fix: string }) {
  const [open, setOpen] = useState<string | null>(null);
  return (
    <>
      <Button onClick={() => setOpen(r.legal_entity_id)}>{t("setup.golive.fixOf", { fix, name: r.name })}</Button>
      {open && <RegisterHost entityId={open} onClose={() => setOpen(null)} />}
    </>
  );
}
