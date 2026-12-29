import { expect, test } from "@playwright/test";
import { expectAccessible } from "./a11y";
import { confirmGrantNotice, grantAccess } from "./access-flows";
import { letGrantsAge } from "./second-person-fixture";
import { apiOf, bearerOf, codeOf } from "./helpers/api";
import { expectDrafts, cellOf, officeSchedule, openMonth } from "./helpers/attendance-records";
import { chooseRadio, firstSignIn, go, kstDate, option, registerEmployee, reloadAndWait, stepUp, takeCode, unique } from "./flows";
import { tenantInSetup } from "./setup-flows";
import { clearShifts } from "./stability";

const today = kstDate();
const lastMonth = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)) - 2, 1)).toISOString().slice(0, 7);
const monthName = new Intl.DateTimeFormat("ko-KR", { timeZone: "UTC", year: "numeric", month: "long" }).format(new Date(`${lastMonth}-15T00:00:00Z`));
const LOCKS = "/people/period-locks";

// att-closed-month-unlock (P0): a closed 근태 month refused every write, and an approved period unlock never reopened
// it. Closed is read-only and links to the unlock of the lock behind the close; while unlocked the month takes a save
// and says when it locks again; the early re-lock closes it again. Every refusal is asserted at the server too.
test("마감된 달: read-only with the unlock path, editable while unlocked, closed again on re-lock", { tag: ["@hr", "@regression"] }, async ({ browser }) => {
  test.setTimeout(600_000); // a setup tenant, a linked authority and a schedule through the UI, then close, unlock, save, re-lock
  const slug = "attclose";
  const { admin: operator } = await tenantInSetup(browser, slug, "근태마감주식회사", false, "본사", "none");
  const operatorApi = apiOf(operator, bearerOf(operator));
  // The sole-authority unlock path is available during setup and requires a linked person.
  await registerEmployee(operator, { name: "김마감", number: "C-AUTHORITY", unit: "본사", hired: kstDate(-60) });
  await operator.getByRole("button", { name: "계정 초대", exact: true }).click();
  await stepUp(operator.getByRole("dialog", { name: "계정 초대" }), "패스키로 확인하고 계정 초대", operator.getByLabel("로그인 코드", { exact: true }));
  const admin = await firstSignIn(browser, await takeCode(operator));
  const bearer = bearerOf(admin);
  await registerEmployee(operator, { name: "윤하준", number: "C-0001", unit: "본사", hired: kstDate(-60) });
  // The schedule covers the whole month closed below: a day without one would hold the close.
  await officeSchedule(operator, "direct", `${lastMonth}-01`);
  await grantAccess(operator, "김마감", "full");
  await go(admin, "/", true);
  await reloadAndWait(admin);
  await confirmGrantNotice(admin, "full");
  letGrantsAge(unique(slug), "김마감");
  const api = apiOf(admin, bearer);
  const people = (await (await api("/employees?limit=10")).json()) as { items: { id: string; name: string }[] };
  const yoon = people.items.find((p) => p.name === "윤하준")!.id;
  const history = async () => ((await (await api(`/attendance/people/${yoon}/month?month=${lastMonth}`)).json()) as { days: { date: string; plan: { kind: string } }[]; history: unknown[] });
  const date = (await history()).days.filter((d) => d.plan.kind === "WORK").at(-1)!.date;
  const save = (value: string) => api("/attendance/entries", "POST", { cells: [{ employee_id: yoon, work_date: date, value }], source: "MANUAL", evidence: { kind: "PAPER_SHEET" } }, { "Idempotency-Key": `closed-month-${value}-${Date.now()}` });
  const refusedCode = async (value: string) => {
    const res = await save(value);
    const body = (await res.json()) as { error?: { details?: { refused?: { code?: string }[] } } };
    return [res.status(), await codeOf(res), body.error?.details?.refused?.[0]?.code];
  };

  // A month closes only once every work day is recorded; yoon's chosen day differs from the value typed into it later.
  // The admin is the closer's own linked account, which may not write its own row: the operator, linked to no one, records every row.
  for (const person of people.items) {
    const month = (await (await api(`/attendance/people/${person.id}/month?month=${lastMonth}`)).json()) as { days: { date: string; plan: { kind: string } }[] };
    const cells = month.days.filter((d) => d.plan.kind === "WORK").map((d) => ({ employee_id: person.id, work_date: d.date, value: person.id === yoon && d.date === date ? "10-18" : "=" }));
    const filled = await operatorApi("/attendance/entries", "POST", { cells, source: "MANUAL", evidence: { kind: "PAPER_SHEET" } }, { "Idempotency-Key": `closed-month-fill-${person.id}` });
    expect(filled.status(), await filled.text()).toBe(201);
  }
  const recorded = (await history()).history.length;
  expect(recorded).toBeGreaterThan(0);

  // The close board reads saved facts; the close itself is committed at the API.
  const close = await api("/attendance/closes", "POST", { month: lastMonth, attest: true });
  expect(close.status()).toBe(201);
  const receipt = await close.json();
  const boardResponse = await api(`/attendance/closes?month=${lastMonth}`);
  expect(boardResponse.status()).toBe(200);
  const board = await boardResponse.json();
  expect(board.items).toHaveLength(1);
  const closeRecord = board.items[0].close as { closed_at: string; attested_at: string; period_lock_id: string };
  expect(receipt.closed_at).toBe(closeRecord.closed_at);
  expect(receipt.attested_at).toBe(closeRecord.attested_at);
  expect(Number.isFinite(Date.parse(closeRecord.closed_at))).toBe(true);
  await go(admin, `/attendance?tab=close&month=${lastMonth}`);
  const closeBoard = admin.getByRole("grid", { name: "월 마감", exact: true });
  await expect(closeBoard.getByRole("columnheader", { name: "휴가 승인 대기", exact: true })).toBeVisible();
  await expect(closeBoard.getByText(`${board.items[0].pending_leave}건 · 마감 시점`, { exact: true }).first()).toBeVisible();
  await expect(closeBoard.getByRole("columnheader", { name: "기간 잠금", exact: true })).toBeVisible();
  await expect(closeBoard.locator("time")).toHaveAttribute("datetime", closeRecord.closed_at);
  await expect(closeBoard.locator("time")).not.toHaveText(/^[—–]$/);
  await expect(closeBoard.getByRole("link", { name: "기간 잠금 해제 요청", exact: true })).toHaveAttribute("href", `${LOCKS}?unlock=${closeRecord.period_lock_id}`);

  // Closed: read-only with the one way to change it; typing leaves no draft, and the server refuses a save.
  await go(admin, `/attendance?month=${lastMonth}`);
  const grid = await openMonth(admin, lastMonth);
  const closed = admin.getByText(`${monthName} 근태는 마감되어 읽기만 할 수 있습니다 · 변경하려면 기간 잠금 해제를 요청합니다`);
  await expect(closed).toBeVisible();
  await cellOf(admin, "윤하준", date).click();
  await admin.keyboard.type("9-18");
  await admin.keyboard.press("Enter");
  await expect(admin.getByRole("status").filter({ hasText: `${monthName} 마감 · 읽기만` })).toBeVisible();
  await expectDrafts(admin, 0);
  expect(await refusedCode("9-18")).toEqual([422, "cells_refused", "entry_month_closed"]);
  expect((await history()).history).toHaveLength(recorded);
  await expectAccessible(admin, "closed month");
  // Typing in a closed row, then leaving the month (back-navigation): nothing is kept, and the note says why.
  await admin.getByRole("button", { name: "다음 달" }).click();
  await admin.getByRole("button", { name: "이전 달" }).click();
  await expect(closed).toBeVisible();
  await cellOf(admin, "윤하준", date).click();
  await admin.keyboard.type("9-18");
  await admin.goBack();
  await expect(admin.getByRole("status").filter({ hasText: "윤하준의 줄이 화면에서 빠졌습니다 · 마감된 달이라 입력하던 값은 남기지 않았습니다" })).toBeVisible();
  await admin.goForward();
  await expect(closed).toBeVisible();
  await expectDrafts(admin, 0);

  // The banner opens this lock's unlock on 기간 잠금: the sole close authority unlocks for one day, flagged for review.
  await admin.getByRole("link", { name: "기간 잠금 해제 요청" }).click();
  const dialog = admin.getByRole("dialog", { name: `급여 ${monthName} 잠금 해제` });
  await option(admin, "해제 사유", "소급 정정").click();
  await dialog.getByLabel("해제 메모").fill("9월 근태 누락분 반영");
  await dialog.getByRole("button", { name: /^1일 동안/ }).click();
  await dialog.getByRole("button", { name: "패스키로 확인하고 잠금 해제" }).click();
  await expect(admin.getByRole("status").filter({ hasText: "잠금을 해제했습니다" })).toBeVisible();

  // Reopened: the banner says until when, and the cell saves with 근거.
  // Period-lock layout is audited by its own spec; measure this attendance read from its arrival.
  await admin.evaluate(clearShifts);
  await go(admin, `/attendance?month=${lastMonth}`);
  await openMonth(admin, lastMonth);
  await expect(admin.getByText(new RegExp(`${monthName} 근태는 기간 잠금 해제로 변경할 수 있습니다 · .+에 다시 잠김`))).toBeVisible();
  await expectAccessible(admin, "reopened month");
  await cellOf(admin, "윤하준", date).click();
  await admin.keyboard.type("9-18");
  await admin.keyboard.press("Enter");
  await grid.focus();
  await admin.keyboard.press("ControlOrMeta+s");
  const sheet = admin.getByRole("complementary", { name: /저장 · 초안 1칸/ });
  await chooseRadio(sheet, /출근부 \(종이\)/);
  const saved = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/attendance/entries");
  await sheet.getByRole("button", { name: "1칸 저장" }).click();
  expect((await saved).status()).toBe(201);
  await expect(admin.getByRole("status").filter({ hasText: "1칸을 저장했습니다" })).toBeVisible();
  expect((await history()).history).toHaveLength(recorded + 1);

  // Re-locked early (one click on 기간 잠금): closed again, at the screen and at the server.
  await go(admin, LOCKS);
  await admin.getByRole("button", { name: "해제됨 1" }).click();
  await admin.getByRole("row", { name: /소급 정정/ }).getByRole("button", { name: `급여 ${monthName} 지금 다시 잠금` }).click();
  await expect(admin.getByRole("status").filter({ hasText: `급여 ${monthName} 기간을 잠갔습니다` })).toBeVisible();
  await go(admin, "/attendance");
  await openMonth(admin, lastMonth);
  await expect(closed).toBeVisible();
  expect(await refusedCode("8-17")).toEqual([422, "cells_refused", "entry_month_closed"]);
  expect((await history()).history).toHaveLength(recorded + 1);
});
