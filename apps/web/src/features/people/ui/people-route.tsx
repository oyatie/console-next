import { useQuery } from "@tanstack/react-query";
import { Outlet, useChildMatches, useLocation } from "@tanstack/react-router";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal, type AccessRequirement } from "../../../reference/authz/domain/access";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { People } from "../People";
import { parsePeopleTab } from "../domain/people-tabs";
import { RegisterToast } from "./register-toast";
import { consoleRosterLayout } from "./use-roster-layout";
import s from "./roster.module.css";

// Opened at the roster itself, its table's code comes with the page's own, not after the first answers.
if (globalThis.location?.pathname === "/people" && !/[?&](tab|view)=/.test(location.search)) void consoleRosterLayout.preload().catch(() => undefined);

const REGISTER: AccessRequirement = { domain: "hr_basic", level: "edit" };

/**
 * The /people route: the People page (roster or accounts), the action a child route opens over it (the registration
 * sheet at /people/new), and the receipt of the last registration, which outlives the sheet.
 */
export function PeopleRoute() {
  // While a sheet is open it shows its own receipt; the page's would sit under the sheet's backdrop.
  const sheet = useChildMatches().length > 0;
  // On a desktop the child is a page of its own, so nothing of the roster is drawn or read under it.
  const page = useIsDesktop() && sheet;
  const roster = parsePeopleTab(useLocation().search.tab) === "roster";
  const content = (
    <>
      {/* On a phone the sheet covers the whole screen: the roster under it is not laid out at all (its filter row is wider
          than a phone and would scroll the page sideways behind the sheet). */}
      {!page && <div className={sheet ? `${s.pageWrap} ${s.under}` : s.pageWrap}>
        <People />
      </div>}
      <Outlet />
      {!sheet && <RegisterToast away={!roster} />}
    </>
  );
  // Only a gate with something to show (its wait, its refusal) wraps the page: wrapping it for a reader the route's own
  // guard already read as allowed would remount the roster under the opening sheet and move its foot.
  const access = useQuery({ ...myAccessQuery, enabled: false });
  const allowed = access.data !== undefined && accessRefusal(access.data, REGISTER) === null;
  return sheet && !allowed ? <AccessGate {...REGISTER}>{content}</AccessGate> : content;
}
