// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, useEffect, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useRouteContext, useSearch } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import type { ReadState } from "../../../lib/react/query-view";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal, type AccessRequirement } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Receipt } from "../../../ui/receipt/receipt";
import { buttonClass } from "../../../ui/button/button-class";
import { ListRecord } from "../../../ui/patterns/list-record";
import { BulkBatchHistory } from "./bulk-batch-history";
import { BulkPage } from "./bulk-page";
import { BulkSheet } from "./roster-actions";
import { NoticeListPage } from "./notice-list-page";
import { PeoplePageTabs } from "./people-page-tabs";
import { bulkReceipt } from "../api/bulk-receipt";
import { bulkDraft } from "../../../reference/lifecycle/api/bulk-draft";
import s from "./appointments-content.module.css";

const READY_Q: ReadState = { isPending: false, error: null, data: { ready: true }, refetch: () => {} };
const DEFAULT_APPOINTMENTS_NEED: AccessRequirement = {
  allOf: [
    operationAccess["GET /api/v1/employees"],
    operationAccess["GET /api/v1/org-structure"],
    operationAccess["POST /api/v1/employees/lifecycle-events/bulk/preview"],
  ],
};
const DEFAULT_NOTICES_NEED: AccessRequirement = operationAccess["GET /api/v1/appointment-notices"];

/** Host the existing governed appointment flow and its notices on either /people?tab=appointments or /people/appointments. */
export function AppointmentsContent({
  tabs,
  routePath = "/people",
}: {
  tabs?: ReactNode;
  routePath?: "/people" | "/people/appointments";
} = {}) {
  const { bulk } = useSearch({ strict: false }) as { bulk?: "paste" };
  const context = useRouteContext({ strict: false }) as {
    peopleAccess?: { appointments?: AccessRequirement; notices?: AccessRequirement };
  };
  const navigate = useNavigate();
  const access = useQuery(myAccessQuery);
  const bulkHistoryEnabled = useReleaseToggle("hr-bulk-history");
  const [receipt, setReceipt] = useState<string>();
  // The appointment an import's result filled in, for the sheet this address opens; the next one starts empty.
  const [handed, setHanded] = useState(bulkDraft.peek);
  useEffect(() => bulkDraft.clear(), []);
  const appointmentsNeed = context.peopleAccess?.appointments ?? DEFAULT_APPOINTMENTS_NEED;
  const noticesNeed = context.peopleAccess?.notices ?? DEFAULT_NOTICES_NEED;
  const close = () => {
    setHanded(null);
    void navigate({
      to: routePath,
      search: (previous: Record<string, unknown>) => ({ ...previous, bulk: undefined }),
      replace: true,
    } as never);
  };
  const appointmentsAllowed = Boolean(access.data && accessRefusal(access.data, appointmentsNeed) === null);

  return (
    <ListRecord
      tabs={tabs}
      q={READY_Q}
      head={{
        title: t("roster.page.appointments"),
        primary: appointmentsAllowed
          ? (
              <Link
                className={buttonClass("primary")}
                to={routePath}
                search={previous => ({ ...previous, bulk: "paste" })}
              >
                {t("bulk.openPaste")}
              </Link>
            )
          : undefined,
      }}
      notes={
        <div className={s.composer}>
          <AccessGate {...appointmentsNeed}>
            {receipt && <Receipt state="recorded" message={receipt} />}
            <BulkPage embedded />
            {bulk === "paste" && (
              <Suspense fallback={null}>
                <BulkSheet
                  source={handed ?? { paste: "" }}
                  onClose={close}
                  onDone={(message, batches) => {
                    // The result is the roster it changed: everyone in their new place, under the batch's receipt.
                    bulkReceipt.hand(message, batches);
                    void navigate({
                      to: "/people",
                      search: (previous: Record<string, unknown>) => ({ ...previous, tab: undefined, bulk: undefined, view: undefined, sel: undefined, sel2: undefined }),
                      replace: true,
                    } as never);
                    // The link that opened the sheet is gone with the tab: the roster's heading takes focus.
                    focusSoon("people-title");
                  }}
                />
              </Suspense>
            )}
          </AccessGate>
        </div>
      }
      list={
        <div className={s.notices}>
          {bulkHistoryEnabled && appointmentsAllowed ? <BulkBatchHistory onRescinded={setReceipt} /> : null}
          <AccessGate {...noticesNeed} layout="list">
            <NoticeListPage embedded />
          </AccessGate>
        </div>
      }
      statusSegments={[{ id: "scope", tone: "strong", content: t("roster.page.appointments") }]}
    />
  );
}

/** First-class /people/appointments route component. */
export function AppointmentsRoute() {
  return (
    <AppointmentsContent
      tabs={<PeoplePageTabs current="appointments" onRoute="/people/appointments" />}
      routePath="/people/appointments"
    />
  );
}
