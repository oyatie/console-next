// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { finishSignOut } from "@console/api";
import { t } from "@console/i18n";
import { Banner } from "../ui/banner/banner";
import { Button } from "../ui/button/button";

/** A sign-out this browser still owes the server: sent again as the page opens, and by the button while it does not get through. */
export function OwedSignOut() {
  const [owed, setOwed] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => void finishSignOut().then((done) => setOwed(!done)), []);
  const again = async () => {
    setBusy(true);
    setOwed(!(await finishSignOut()));
    setBusy(false);
  };
  return owed && (
    <Banner tone="warn" live="polite" actions={<Button size="sm" disabled={busy} onClick={() => void again()}>{t("auth.login.signOut.retry")}</Button>}>
      {t("auth.login.signOut.failed")}
    </Banner>
  );
}
