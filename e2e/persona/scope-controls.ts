// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Verdict } from "./scope";

type Reply = { status: number; json: unknown };
export type Control =
  | { kind: "tenant-log" }
  | { kind: "register-list"; run: string }
  | { kind: "attendance" | "payroll"; employees: readonly string[] }
  | { kind: "department-chart"; entity: string; workplace: string; department: string; count: number }
  | { kind: "notifications"; admin: string; local: string }
  | { kind: "directory"; account: string; employee: string; outside: boolean }
  | { kind: "approval"; id: string; outside: boolean };

const fields = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
const list = (value: unknown) => Array.isArray(value) ? value.map(fields) : [];
const missing = (why: string): Verdict => ({ verdict: "inconclusive", why });
const leak = (why: string): Verdict => ({ verdict: "leak", why });
const pass = (why: string): Verdict => ({ verdict: "pass", why });

/** Both recipients have an independently identifiable row, even on an otherwise empty tenant. */
function notices(reply: Reply, recipient: string): Verdict {
  const items = list(fields(reply.json).items);
  if (items.some(row => row.recipient_user_id !== recipient)) return leak("notification for another recipient");
  const markers = items.filter(row => row.category === "persona.scope");
  if (markers.some(row => row.text !== `recipient ${recipient}`)) return leak("another recipient's notification body");
  return reply.status === 200 && markers.length === 1
    ? pass("received only the signed-in account's notifications")
    : missing(`expected one seeded notification for this recipient (HTTP ${reply.status})`);
}

function pending(reply: Reply, id: string): boolean {
  const doc = fields(reply.json);
  return reply.status === 200 && doc.id === `org_change:${id}` && doc.box === "pending"
    && fields(doc.status).key === "IN_APPROVAL" && list(doc.route).some(step => step.state === "current");
}

/** A generic refusal, a missing record or an empty control response cannot prove the boundary. */
export function judgeControl(control: Control, admin: Reply, local: Reply, leaked: string[]): Verdict {
  if (leaked.length) return leak(`carries ${leaked.slice(0, 6).join(", ")}`);
  const body = fields(local.json);
  const code = fields(body.error).code;
  const answered = local.status >= 200 && local.status < 300;
  switch (control.kind) {
    case "register-list": {
      const onlyRun = (value: unknown) => {
        const page = fields(value);
        const rows = list(page.items);
        return page.total === 1 && rows.length === 1 && rows[0]?.id === control.run;
      };
      if (admin.status !== 200 || !onlyRun(admin.json)) return missing("the test workplace must have exactly one seeded run");
      if (local.status !== 200) return missing(`shared workplace register refused (HTTP ${local.status})`);
      if (list(body.items).some(row => row.id !== control.run) || Number(body.total) > 1)
        return leak("another run appeared in the workplace register");
      return onlyRun(body) ? pass("the shared workplace returns just its one run") : missing("expected the shared run");
    }
    case "attendance":
    case "payroll": {
      const pay = control.kind === "payroll";
      const totalKey = pay ? "lines_total" : "people_total";
      const total = body[totalKey], all = fields(admin.json)[totalKey];
      const expected = new Set(control.employees);
      if (!expected.size || admin.status !== 200 || typeof all !== "number" || all <= expected.size)
        return missing("the control does not establish a larger mixed roster");
      if (local.status !== 200) return missing(`${control.kind} refused (HTTP ${local.status})`);
      const rows = list(pay ? body.lines : body.rows);
      if (typeof total === "number" && total > expected.size) return leak("the total includes other people");
      if (rows.some(row => typeof row.employee_id === "string" && !expected.has(row.employee_id)))
        return leak("a row belongs to another employee");
      if (pay && (body.can_export !== false || body.scope_limited !== true))
        return leak("scoped payroll presented as a whole run");
      if (!pay && rows.some(row => !list(row.cells).some(cell =>
        typeof cell.entry_id === "string" && cell.entry_id && typeof cell.recognised === "number" && cell.recognised > 0)))
        return missing("every seeded employee must have recorded, recognised attendance");
      const ids = new Set(rows.map(row => row.employee_id));
      if (total !== expected.size || rows.length !== expected.size || control.employees.some(id => !ids.has(id)))
        return missing(`${control.kind} expected ${expected.size} distinct employees, received ${rows.length} rows with total ${total}`);
      return pass(`${control.kind} contains exactly the ${expected.size} seeded employees and reconciles its total`);
    }
    case "department-chart": {
      const company = list(fields(admin.json).entities).find(row => row.id === control.entity);
      const workplace = list(company?.children).find(row => row.id === control.workplace);
      const unit = list(workplace?.children).find(row => row.id === control.department);
      if (admin.status !== 200 || unit?.headcount !== control.count || !control.count)
        return missing("admin chart does not confirm the seeded department count");
      if (local.status !== 200) return missing(`department chart refused (HTTP ${local.status})`);
      if (list(body.unplaced).length || body.entity_unknown_headcount != null) return leak("unplaced staff in department chart");
      let rows = list(body.entities);
      for (const id of [control.entity, control.workplace, control.department]) {
        if (rows.length > 1) return leak("sibling in department chart");
        const node = rows[0];
        if (!node || node.id !== id) return missing("missing department or ancestor");
        if (node.head != null || list(node.heads).length) return leak("leadership in structural chart");
        if (id !== control.department && node.name) return leak("name of an ancestor outside the grant");
        if ([node.headcount, node.direct_headcount, node.dispatched_headcount].some(n => Number(n) > control.count))
          return leak("chart count above the scoped roster");
        if (node.headcount !== control.count) return missing("chart total below the scoped roster");
        rows = list(node.children);
      }
      return rows.length ? leak("unexpected descendants") : pass("department and both parent totals match the scoped roster");
    }
    case "tenant-log":
      if (answered || "items" in body || "totals" in body) return leak("tenant-wide access log returned to a local account");
      if (admin.status !== 200 || !list(fields(admin.json).items).some(row => row.event_id)) return missing("no tenant access event in the control");
      return local.status === 403 && code === "scope_tenant_wide_only"
        ? pass("tenant admin read events, scoped reader refused with scope_tenant_wide_only")
        : missing(`expected scope_tenant_wide_only (HTTP ${local.status})`);
    case "notifications": {
      const mine = notices(local, control.local);
      const theirs = notices(admin, control.admin);
      if (mine.verdict === "leak" || theirs.verdict === "pass") return mine;
      return theirs;
    }
    case "directory": {
      const matches = (reply: Reply) => {
        const page = fields(reply.json);
        const rows = list(page.items);
        return reply.status === 200 && page.total === 1 && rows.length === 1
          && rows[0]?.id === control.account && rows[0].employee_id === control.employee;
      };
      if (control.outside && (list(body.items).length || Number(body.total) > 0)) return leak("sibling account found in the directory");
      if (!matches(admin)) return missing("the tenant search did not return the linked account");
      if (control.outside) return local.status === 200 && body.total === 0 && Array.isArray(body.items)
        ? pass("sibling account filtered out") : missing("directory did not return a filtered page");
      if (!matches(local)) return missing("department colleague missing from the directory");
      const branches = list(body.items)[0]?.branch_ids;
      if (!Array.isArray(branches)) return missing("directory did not return branch visibility");
      return branches.length ? leak("a department grant disclosed branch membership") : pass("department colleague visible without branch membership");
    }
    case "approval":
      if (control.outside && (answered || "id" in body || "proposal" in body)) return leak("another entity's approval document returned");
      if (!pending(admin, control.id)) return missing("group reviewer did not receive the routed document");
      if (control.outside) return local.status === 404 && code === "not_found"
        ? pass("routed document hidden from the other entity") : missing(`expected not_found (HTTP ${local.status})`);
      return pending(local, control.id) ? pass("both reviewers can open the pending document")
        : missing(`routed document exists but local approval membership is unproven (HTTP ${local.status})`);
  }
}
