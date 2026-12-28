import { expect, test, type Page } from "@playwright/test";
import { expectAccessible } from "../a11y";
import { clickCounter } from "../clicks";
import { go, shownDate } from "../flows";
import { reasonChip } from "../helpers/lifecycle";
import { startOperations } from "../setup-flows";
import { clearShifts } from "../stability";
import { cardHeading, correctName, cutRecordUpdates, openByNumber, pick, restoreRecordUpdates, sheet } from "./steps";
import { HERO, ROWS, saeonInSetup, staffSaeon } from "./universe";
import { expectGovernedBirthReveal } from "../helpers/privacy";
import { expectStat, rosterStat } from "../helpers/roster";
import { ko } from "../../packages/i18n/src/catalogs/ko";
import { setTheme } from "../shell";

// The employee record (spec employee-ux/final E1 E2 E4 E9 E10 E12) as a solo HR administrator, from an empty database
// through the product: the click budgets of spec §5 and the refusals each screen must show (owner rule 2026-10-07).

const dark = (page: Page, on: boolean) => setTheme(page, on ? "dark" : "light");

test("roster: first run, counts that add up, 3-year retention, a void in setup and one refused", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(600_000); // a tenant from nothing, 34 people imported, then the journey
  const { admin: a } = await saeonInSetup(browser, "saeonroster");
  await go(a, "/people");
  // E12-first-run: one registration path and one import path; nothing pretends to list people.
  await expect(a.getByRole("heading", { name: "아직 직원이 없습니다" })).toBeVisible();
  await expect(a.getByText(/조직 구조 준비됨/)).toHaveCount(0);
  await expect(a.getByRole("main").getByRole("link", { name: /^직원 등록/ })).toHaveCount(1);
  await expect(a.getByRole("main").getByRole("link", { name: "가져오기", exact: true })).toHaveCount(1);
  await expect(a.getByRole("button", { name: "붙여넣기" })).toHaveCount(0);
  await expectAccessible(a, "E12 first run");
  await staffSaeon(a);
  // The import went through the API behind this page's back: a fresh load reads it (the app's own import invalidates).
  await a.goto("/people");

  // E1: the pressed count is the list's; 재직 and 휴직 counted apart, 입사 예정 apart, the exited behind their own status with the retention the law sets.
  await expect(rosterStat(a, ko["roster.view.current"]).button).toHaveAttribute("aria-pressed", "true", { timeout: 15_000 });
  await expectStat(a, ko["roster.view.current"], "31");
  await expectStat(a, ko["roster.status.ACTIVE"], "29");
  await expectStat(a, ko["roster.status.ON_LEAVE"], "1");
  await expectStat(a, ko["people.stat.preHire"], "1");
  await expectAccessible(a, "E1 roster");
  await dark(a, true);
  await expectAccessible(a, "E1 roster (dark)");
  await dark(a, false);
  await expectStat(a, ko["people.stat.exited"], "3");
  await rosterStat(a, ko["people.stat.exited"]).button.click();
  await expect(a.getByRole("note").filter({ hasText: "근로기준법 제42조" })).toHaveCount(0);
  await expect(a.getByRole("row", { name: /최도현/ })).toContainText(shownDate("2028-11-17"));
  // E9-exited: the read-only peek of an exit (retention, what follows past it, the other ways on).
  await a.getByRole("rowheader", { name: "최도현" }).click();
  await expect(a.getByRole("complementary").getByText("보존 기한", { exact: true })).toBeVisible();
  await expectAccessible(a, "E9 exit peek");
  await a.getByRole("complementary").getByRole("button", { name: "직원 상세 닫기" }).click();
  await expect(a.getByRole("complementary")).toHaveCount(0);

  // Even within the retention period, setup records the original register's custody automatically.
  // The sheet must follow the server's end options for this exited person.
  await a.getByRole("rowheader", { name: "최도현" }).click();
  const options = a.waitForResponse((r) => r.request().method() === "GET" && new URL(r.url()).pathname.endsWith("/end-options"));
  await a.getByRole("complementary").getByRole("link", { name: "등록 취소", exact: true }).click();
  const response = await options;
  expect(response.status()).toBe(200);
  expect(await response.json()).toMatchObject({ cancel_route: "DELETE", register_confirmation_required: false });
  await expect(sheet(a).getByRole("button", { name: "직원 등록 1명 삭제", exact: true })).toBeEnabled();
  await expect(sheet(a).getByRole("checkbox")).toHaveCount(0);
  await a.keyboard.press("Escape");

  // E9-void in setup: a pre-hire registered by mistake goes in ≤ 6 clicks (spec §5) through CRUD's sheet (the setup delete),
  // and the roster drops it.
  const c = clickCounter();
  await openByNumber(a, "10655", "백시우");
  await c.click(a.getByRole("group", { name: "인사카드 동작" }).getByRole("button", { name: "더 보기" }));
  await c.click(a.getByRole("menuitem", { name: /등록 취소/ }));
  const voiding = sheet(a);
  const commit = voiding.getByRole("button", { name: "직원 등록 1명 삭제", exact: true });
  await expect(commit).toBeVisible();
  // A setup delete asks no reason: the server records its own.
  await expect(voiding.getByRole("radiogroup", { name: /취소하는 이유/ })).toHaveCount(0);
  await expect(voiding.getByRole("checkbox")).toHaveCount(0);
  await expectAccessible(a, "E9 void sheet");
  await c.click(commit);
  await expect(voiding).toBeHidden();
  expect(c.done("E9 void a mistaken registration")).toBeLessThanOrEqual(6);
  await go(a, "/people");
  await expectStat(a, ko["people.stat.preHire"], "0");
  // The voided registration is kept apart from the exited: listed with its number (never reused) and the reason.
  await rosterStat(a, ko["people.stat.exited"]).button.click();
  await a.getByRole("group", { name: "퇴직자 목록" }).getByRole("button", { name: /^취소된 등록 1$/ }).click();
  // A delete in setup destroys the personal data at once (the name reads as destroyed); the row names it a setup delete.
  await expect(a.getByRole("table", { name: "취소된 등록" }).getByRole("row").filter({ hasText: "운영 시작 전 삭제" })).toBeVisible();
  await expectAccessible(a, "E9 voided registrations");
});

test("record card: birth date and RRN open only through governed reveals", { tag: ["@hr", "@regression"] }, async ({ browser }) => {
  test.setTimeout(600_000); // a tenant from nothing, 34 people imported, then the journey
  const { admin: a } = await saeonInSetup(browser, "saeonprivacy");
  await staffSaeon(a);
  await startOperations(a);
  await openByNumber(a, HERO.no, HERO.name);
  const person = ROWS.find(r => r.no === HERO.no)!;
  await expectGovernedBirthReveal(a, a.locator("#f-birth_date"), person.birth);

  const rrnField = a.getByRole("region", { name: "인적사항" });
  await expect(rrnField).toContainText("••••••-•••••••");
  await a.getByRole("button", { name: "주민등록번호 보기 · 사유를 선택합니다" }).click();
  await expect(a.getByRole("dialog").getByRole("button", { name: "보기", exact: true })).toBeDisabled();
  await a.getByRole("radiogroup", { name: /왜 봅니까/ }).locator("label").first().click();
  await expectAccessible(a, "E2 RRN reveal");
  const opened = a.waitForResponse(r => r.url().endsWith("/rrn/reveal") && r.request().method() === "POST");
  await a.getByRole("dialog").getByRole("button", { name: "보기", exact: true }).click();
  expect((await opened).ok()).toBe(true);
  await expect(rrnField).toContainText(person.rrn!);
  await rrnField.getByRole("button", { name: "가리기", exact: true }).click();
  await expect(rrnField).not.toContainText(person.rrn!);
  await expect(rrnField).toContainText("••••••-•••••••");
});

test("record card: a hire date corrected within budget, a taken number refused, a stale sheet keeps what was typed", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(600_000); // a tenant from nothing, 34 people imported, then the journey
  const { admin: a } = await saeonInSetup(browser, "saeoncard");
  await staffSaeon(a);
  await startOperations(a);
  const c = clickCounter();
  // ⌘K 사번 Enter opens the record without a click (spec §3).
  await go(a, "/people");
  await expect(a.getByRole("searchbox", { name: "이름 또는 사번" })).toBeVisible();
  // The card measurement starts after roster setup, before navigating to the card.
  await a.evaluate(clearShifts);
  await a.keyboard.press("ControlOrMeta+k");
  await a.getByRole("searchbox", { name: "찾기와 이동" }).fill(HERO.no);
  await expect(a.getByRole("option", { name: new RegExp(`^${HERO.name} ${HERO.no}`) })).toBeVisible(); // the person, first
  await a.keyboard.press("Enter");
  await expect(cardHeading(a)).toBeVisible();
  await expectAccessible(a, "E2 card");
  await dark(a, true);
  await expectAccessible(a, "E2 card (dark)");
  await dark(a, false);

  // E4-hire-correct: 정정만 → date → reason → 정정 요청 (≤ 7 with the proofs spec §5 counts; 증빙 is not served).
  await c.click(a.getByRole("button", { name: "입사일 수정", exact: true }));
  const fix = sheet(a);
  await fix.getByRole("textbox", { name: "입사일" }).fill("2019-03-04");
  await expect(fix).toContainText(shownDate("2019-03-04"));
  await c.click(pick(fix, /왜 정정합니까/, "원본 서류와 다름"));
  await expectAccessible(a, "E4 hire-date correction");
  await c.click(fix.getByRole("button", { name: "인사 정보 1명 정정", exact: true }));
  await expect(a.getByRole("status").filter({ hasText: "검토 표시" })).toBeVisible();
  expect(c.done("E4 correct a mistyped hire date")).toBeLessThanOrEqual(7);
  await expect(a.getByRole("group", { name: "소속" })).toContainText(shownDate("2019-03-04"));

  // E4-empno-change (refusal): a number someone holds is named with its holder; pressing goes back to it, nothing changes.
  await a.getByRole("group", { name: "인사카드 동작" }).getByRole("button", { name: "더 보기" }).click();
  await a.getByRole("menuitem", { name: "사번 변경" }).click();
  const empno = sheet(a);
  await expect(empno.getByText(/지금 사번·예전 사번·취소한 등록·예약된 번호/)).toHaveCount(0);
  await empno.getByRole("textbox", { name: "새 사번" }).fill("10422");
  await expect(empno.getByText(/이미 쓰는 사번입니다/)).toBeVisible();
  await expect(empno.getByRole("textbox", { name: "새 사번" })).toHaveAccessibleDescription(/이미 쓰는 사번입니다/);
  await pick(empno, /언제부터/, "오늘부터").click();
  await reasonChip(empno, "사번 체계 변경", "사유").click();
  await empno.getByRole("button", { name: "사번 1명 변경", exact: true }).press("Enter"); // aria-disabled (R9): goes to the number
  await expect(empno.getByRole("textbox", { name: "새 사번" })).toBeFocused();
  await a.keyboard.press("Escape");
  await expect(empno.getByRole("status")).toContainText("한 번 더 누르면 닫습니다");
  await a.keyboard.press("Escape");
  await expect(empno).toBeHidden();
  await expect(cardHeading(a).locator("..")).toContainText(HERO.no);

  // E12-conflict-sheet (refusal): another field was saved after the sheet opened. Nothing is written, the three values
  // show and what was typed stays; read again and kept, mine is saved beside theirs.
  // Which field a colleague changed is told, and another one merged unasked, once hr-corrections is released.
  const mine = await correctName(a, "윤하민");
  const other = await a.context().newPage();
  await other.goto(a.url().split("?")[0]!);
  await other.getByRole("button", { name: "업무 이메일 수정" }).click();
  await other.getByRole("textbox", { name: "업무 이메일" }).fill("hajun@saeon.example");
  await other.getByRole("textbox", { name: "업무 이메일" }).press("Enter");
  await expect(other.getByRole("status").filter({ hasText: "저장했습니다" })).toBeVisible();
  await other.close();
  await mine.click();
  const refused = sheet(a).getByRole("alert");
  const values = async (opened: string, now: string, typed: string) => {
    await expect(refused).toContainText("이 직원의 정보를 변경했습니다");
    for (const [which, value] of [["처음 연 값", opened], ["지금 값", now], ["내가 쓴 값", typed]] as const)
      await expect(refused.getByRole("row").filter({ hasText: which })).toContainText(value);
    await expect(sheet(a).getByRole("textbox", { name: "성명", exact: true })).toHaveValue(typed);
  };
  await values(HERO.name, HERO.name, "윤하민");
  await expectAccessible(a, "E12 conflict in a sheet");
  await refused.getByText("내 값을 지금 상태에 그대로 보냅니다").click();
  await mine.click();
  await expect(sheet(a)).toBeHidden();
  await expect(cardHeading(a, "윤하민")).toBeVisible();
  await expect(a.getByRole("region", { name: "인적사항" })).toContainText("hajun@saeon.example");

  // The same field: dropping mine leaves the record as the other writer left it.
  const again = await correctName(a, "윤하서");
  const third = await a.context().newPage();
  await third.goto(a.url().split("?")[0]!);
  await (await correctName(third, "윤하진")).click();
  await expect(cardHeading(third, "윤하진")).toBeVisible();
  await third.close();
  await again.click();
  await values("윤하민", "윤하진", "윤하서");
  await refused.getByText("내 값을 버리고 지금 값을 둡니다").click();
  await sheet(a).getByRole("button", { name: "닫기", exact: true }).last().click();
  await expect(sheet(a)).toBeHidden();
  await expect(cardHeading(a, "윤하진")).toBeVisible();

  // E12-conflict (refusal): a quick edit that lost a race saves nothing, shows the other value at the field, and the
  // save waits for a choice (none preselected); keeping mine then records it. The race is a change the event stream did
  // not bring in time (when it does, the shown record re-reads before the edit): this tab's stream is down meanwhile.
  await cutRecordUpdates(a);
  await expect(a.getByRole("region", { name: "인적사항" })).toContainText("hajun@saeon.example");
  const rival = await a.context().newPage();
  await rival.goto(a.url().split("?")[0]!);
  await rival.getByRole("button", { name: "개인 이메일 수정" }).click();
  await rival.getByRole("textbox", { name: "개인 이메일" }).fill("theirs@mail.example");
  await rival.getByRole("textbox", { name: "개인 이메일" }).press("Enter");
  await expect(rival.getByRole("status").filter({ hasText: "저장했습니다" })).toBeVisible();
  await rival.close();
  await a.getByRole("button", { name: "개인 이메일 수정" }).click();
  await a.getByRole("textbox", { name: "개인 이메일" }).fill("mine@mail.example");
  await a.getByRole("textbox", { name: "개인 이메일" }).press("Enter");
  const clash = a.getByRole("group", { name: /이 직원의 정보를 변경했습니다/ });
  // The other value shows as the server serves it, masked; only the reveal opens it.
  await expect(clash.getByText(/^그 값 사용 · •{4}$/)).toBeVisible({ timeout: 15_000 });
  await expect(clash.getByRole("radio", { checked: true })).toHaveCount(0);
  await clash.getByRole("button", { name: "선택대로 저장" }).press("Enter"); // nothing chosen: it goes to the choice
  await expect(clash).toBeVisible();
  await expectAccessible(a, "E12 conflict at a field");
  await clash.getByText(/^내 값 유지/).click();
  await clash.getByRole("button", { name: "선택대로 저장" }).click();
  await expect(clash).toBeHidden();
  await expect(a.getByRole("status").filter({ hasText: "개인 이메일 저장했습니다" })).toBeVisible();
  // The stream comes back and its outage note leaves the top bar: what that moved is the test's cut, not a screen's.
  await restoreRecordUpdates(a);
  await a.evaluate(() => void window.__shifts?.splice(0));

  // E10-print: the 인사기록카드 paper beside its options (light and dark; the paper itself stays light).
  await a.getByRole("group", { name: "인사카드 동작" }).getByRole("button", { name: "인사카드 인쇄" }).click();
  await expect(a.getByRole("article", { name: "인쇄 미리 보기" })).toContainText(HERO.no);
  await expectAccessible(a, "E10 print");
  await dark(a, true);
  await expectAccessible(a, "E10 print (dark)");
  await dark(a, false);
  await a.getByRole("button", { name: "닫고 인사카드로" }).click();
});
