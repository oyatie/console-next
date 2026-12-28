// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { finishSignOut } from "@console/api";

/** A sign-out this browser still owes the server: sent again as the page opens, and by `again` while it does not get through. */
export function useOwedSignOut() {
  const [owed, setOwed] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => void finishSignOut().then((done) => setOwed(!done)), []);
  const again = async () => {
    setBusy(true);
    setOwed(!(await finishSignOut()));
    setBusy(false);
  };
  return { owed, busy, again };
}
