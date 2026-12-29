// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { invalidatePaths, type PathPrefix } from "../query";

/** Reads the page under `path` again once `overtaken`: a preview, which is no command, met something the page had not read yet. */
export function useReadAgain(overtaken: boolean, path: PathPrefix) {
  const qc = useQueryClient();
  useEffect(() => {
    if (overtaken) invalidatePaths(qc, [path]);
  }, [overtaken, qc, path]);
}
