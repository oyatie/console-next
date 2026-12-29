// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { treeQuery } from "../api";

/** What a reader of attendance may do beyond reading the days of the people in their range. */
export function useAttendanceRights() {
  const access = useQuery(myAccessQuery).data;
  const may = (operation: keyof typeof operationAccess) => access !== undefined && accessRefusal(access, operationAccess[operation]) === null;
  return {
    /** Reads the schedules of whole workplaces: whoever has a team alone sees its month and its days, not the pages about a workplace. */
    schedules: may("GET /api/v1/attendance/schedule/tree"),
    /** Reads the whole company: whoever reads less is given issues and closes a workplace at a time. */
    whole: access !== undefined && accessRefusal(access, { domain: "hr_basic", level: "view", tenant: true }) === null,
    writes: may("POST /api/v1/attendance/entries"),
  };
}

/** The workplaces and their schedules, not asked for a reader the server refuses them to. */
export function useScheduleTree(date?: string) {
  const { schedules } = useAttendanceRights();
  return useQuery({ ...treeQuery(date), enabled: schedules });
}
