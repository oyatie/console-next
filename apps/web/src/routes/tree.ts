// SPDX-License-Identifier: LicenseRef-Proprietary
import { app, frame, root } from "./app";
import { orgRoutes } from "./org";
import { peopleRoutes } from "./people";
import { identifierRoutes } from "./identifiers";
import { entityRoutes } from "./entity";
import { onboardingRoutes } from "./onboarding";
import { accessRoutes } from "./access";
import { auditRoutes } from "./audit";
import { orgBulkRoutes } from "./org-bulk";
import { requestRoutes } from "./requests";
import { attendanceRoutes } from "./attendance";
import { companyDomainRoute } from "./company-domain";
import { statutoryRoute } from "./statutory";
import { benefitsRoute, overtimeSettingsRoute, settingsRoute } from "./settings";
import { payrollRoutes } from "./payroll";
import { inboxRoute } from "./inbox";
import { approvalsRoute, approvalNewRoute, approvalViewerRoute } from "./approvals";
import { leaveRoute } from "./leave";
import { payslipsRoute } from "./payslips";
import { salesRoutes } from "./sales";
import { consultingRoutes } from "./consulting";
import { complianceRoutes } from "./compliance";
import { inspectionRoutes } from "./inspections";
import { evaluationRoutes } from "./evaluation";
import { meRoutes } from "./me";
import { teamRoutes } from "./team";

export const routeTree = root.addChildren([...frame.signIn, app.addChildren([...frame.screens, ...payrollRoutes, ...orgRoutes, ...entityRoutes, ...onboardingRoutes, companyDomainRoute, ...peopleRoutes, ...identifierRoutes, ...accessRoutes, ...auditRoutes, ...orgBulkRoutes, ...requestRoutes, ...attendanceRoutes, statutoryRoute, settingsRoute, benefitsRoute, overtimeSettingsRoute, inboxRoute, approvalsRoute, approvalNewRoute, approvalViewerRoute, leaveRoute, payslipsRoute, ...meRoutes, ...teamRoutes, ...salesRoutes, ...consultingRoutes, ...evaluationRoutes, ...inspectionRoutes, ...complianceRoutes])]);
