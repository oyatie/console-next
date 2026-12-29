// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "../../../lib/query";
import { isDate } from "../../../ui/date/days";

/** Another first day for a leave request. The server knows its last day, or why it could not be filed. */
export function useOtherDays(id: string, suggested = "") {
  const [start, setStart] = useState(suggested);
  const [invalid, setInvalid] = useState(false);
  const read = useQuery({
    ...get("/api/v2/leave/requests/{id}/other-days", { params: { path: { id }, query: { start_date: start } } }),
    enabled: isDate(start),
    retry: false,
  });
  const days = isDate(start) && read.data && !read.error ? { start_date: start, end_date: read.data.end_date } : undefined;
  return { start, setStart, setInvalid, error: isDate(start) ? read.error : null, days, empty: start === "" && !invalid };
}
export type OtherDays = ReturnType<typeof useOtherDays>;
