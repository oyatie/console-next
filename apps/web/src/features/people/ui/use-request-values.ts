// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { requestValuesQuery } from "../api/request-values";

/** The server's clock may be a little behind this one. */
const SLACK_MS = 5_000;

/** The values of an open request. Past the hourly limit the answer names the time they are shown again: read once more then. */
export function useRequestValues(id: string, enabled: boolean) {
  const read = useQuery({ ...requestValuesQuery(id), enabled });
  const { refetch } = read, at = read.data?.readable_at;
  useEffect(() => {
    if (!at) return;
    const timer = setTimeout(() => void refetch(), Math.max(0, Date.parse(at) - Date.now()) + SLACK_MS);
    return () => clearTimeout(timer);
  }, [at, refetch]);
  return read;
}
