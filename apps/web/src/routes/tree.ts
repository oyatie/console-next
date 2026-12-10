// SPDX-License-Identifier: LicenseRef-Proprietary
import { released } from "../lib/release-toggles";
import { app, frame, root } from "./app";
import { accessRoutes } from "./access";
import { approvalsRoute, approvalNewRoute, approvalViewerRoute } from "./approvals";
import { attendanceRoutes } from "./attendance";
import { auditRoutes } from "./audit";
import { companyDomainRoute } from "./company-domain";
import { complianceRoutes } from "./compliance";
import { consultingRoutes } from "./consulting";
import { entityRoutes } from "./entity";
import { equipmentRoutes } from "./equipment";
import { evaluationRoutes } from "./evaluation";
import { identifierRoutes } from "./identifiers";
import { inboxRoute } from "./inbox";
import { inspectionRoutes } from "./inspections";
import { leaveRoute } from "./leave";
import { mailSettingsRoute } from "./mail-settings";
import { meRoutes, retiredMeRoutes } from "./me";
import { noticeRoutes } from "./notices";
import { notificationsRoute } from "./notifications";
import { onboardingRoutes } from "./onboarding";
import { orgRoutes } from "./org";
import { orgBulkRoutes } from "./org-bulk";
import { payrollRoutes } from "./payroll";
import { payslipsRoute } from "./payslips";
import { peopleRoutes } from "./people";
import { pollsRoute } from "./polls";
import { reportRoutes } from "./reports";
import { requestRoutes } from "./requests";
import { salesRoutes } from "./sales";
import { benefitsRoute, overtimeSettingsRoute, settingsRoute } from "./settings";
import { statutoryRoute } from "./statutory";
import { supportDeskRoutes } from "./support-desk";
import { teamRoutes } from "./team";
import { workOrderRoutes } from "./work-orders";

// Non-core verticals stay unmounted by default until backend feature removal removes their dormant files.
const retiredVerticalRoutes = [
  ...retiredMeRoutes,
  ...salesRoutes,
  ...equipmentRoutes,
  ...workOrderRoutes,
  ...consultingRoutes,
  ...reportRoutes,
  ...evaluationRoutes,
  ...noticeRoutes,
  pollsRoute,
  notificationsRoute,
  mailSettingsRoute,
  ...supportDeskRoutes,
  ...inspectionRoutes,
  ...complianceRoutes,
];

export const routeTree = root.addChildren([
  ...frame.signIn,
  app.addChildren([
    ...frame.screens,
    ...payrollRoutes,
    ...orgRoutes,
    ...entityRoutes,
    ...onboardingRoutes,
    companyDomainRoute,
    ...peopleRoutes,
    ...identifierRoutes,
    ...accessRoutes,
    ...auditRoutes,
    ...orgBulkRoutes,
    ...requestRoutes,
    ...attendanceRoutes,
    statutoryRoute,
    settingsRoute,
    benefitsRoute,
    overtimeSettingsRoute,
    inboxRoute,
    approvalsRoute,
    approvalNewRoute,
    approvalViewerRoute,
    leaveRoute,
    payslipsRoute,
    ...meRoutes,
    ...teamRoutes,
    ...(released("retired-verticals") ? retiredVerticalRoutes : []),
  ]),
]);
