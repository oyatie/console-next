import { expect, type Locator, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";

// The 직원 등록 sheet (spec employee-ux E3), driven as a person does: typing is free, picks are clicks.

type C = { click: (l: Locator) => Promise<void>; select?: (l: Locator, v: string) => Promise<void> };
const plain: C = { click: (l) => l.click() };

/** The registration form: the page's own region from the desktop width, the sheet over the roster below it. */
export const registerSheet = (page: Page) => page.getByRole("dialog", { name: "직원 등록" }).or(page.getByRole("region", { name: "직원 등록", exact: true }));

/** Opens the page's folded extra rows (phone, title, work email); the sheet always shows them. */
export async function openExtra(page: Page, c: C = plain) {
  const more = registerSheet(page).getByRole("group", { name: "추가 정보", exact: true }).locator('button[aria-expanded="false"]');
  if (await more.count()) await c.click(more);
}

export type Person = { name: string; number?: string; unit?: string; workplace?: string; hired: string; type?: "정규직" | "계약직"; contractEnd?: string; phone?: string };

/**
 * Fills the open sheet: name, a typed 사번 when given, the place (searched by `unit`; left alone when the sheet opened
 * with one chosen), the start date typed into its visible field, the type, and the fields the server still needs.
 */
export async function fillRegister(page: Page, p: Person, c: C = plain) {
  const s = registerSheet(page);
  await s.getByRole("textbox", { name: /^이름/ }).fill(p.name);
  if (p.number) {
    await c.click(s.getByRole("radiogroup", { name: /^사번/ }).getByText("직접 입력", { exact: true }));
    const typed = s.getByLabel("사번 직접 입력");
    // The press leads to this field two frames later; a fill sooner lets that move take the next field's text.
    await expect(typed).toBeFocused();
    await typed.fill(p.number);
  }
  if (p.unit) {
    await s.getByRole("combobox", { name: "둘 곳" }).fill(p.unit);
    await c.click(page.getByRole("option", { name: new RegExp(p.unit) }).first());
  }
  // A unit not under a registered workplace asks which one (the org chart made it before the workplace was registered).
  if (p.workplace) await c.click(s.getByRole("radiogroup", { name: /^어느 사업장 소속입니까/ }).getByText(new RegExp(p.workplace)));
  await s.getByRole("textbox", { name: /^입사일/ }).fill(p.hired);
  await s.getByRole("textbox", { name: /^입사일/ }).blur();
  await loadCatalog("ko");
  // The type keeps its label in both styles: Classic draws its options as chips, Console as a list box.
  const type = p.type ?? (p.contractEnd ? "계약직" : "정규직");
  const types = s.getByRole("radiogroup", { name: t("register.type") }).or(s.getByRole("combobox", { name: t("register.type") }));
  if (await types.evaluate(field => field instanceof HTMLSelectElement)) await (c.select ?? ((l, v) => l.selectOption(v).then(() => undefined)))(types, type);
  else await c.click(types.getByText(type, { exact: true }));
  if (p.contractEnd) {
    await s.getByLabel(/^계약 종료일/).fill(p.contractEnd);
    await s.getByLabel(/^계약 종료일/).blur();
  }
  await openExtra(page, c);
  await s.getByRole("textbox", { name: /^휴대전화/ }).fill(p.phone ?? "010-1234-0001");
  await s.getByRole("textbox", { name: /^직위/ }).fill("사원");
  await s.getByRole("textbox", { name: /^기본급/ }).fill("3000000");
}

/** The Console sheet's one commit (등록); its 다음 사람도 등록 switch decides whether the sheet stays open. */
export async function registerCommit(page: Page) {
  await loadCatalog("ko");
  return registerSheet(page).getByRole("button", { name: t("register.run.submit"), exact: true });
}

/** The form's commit for one person, or with `next` the one that goes on to the next person; `null` leaves the switch between them as it stands. */
export async function pressRegister(page: Page, next: boolean | null = false, c: C = plain) {
  await loadCatalog("ko");
  const sheet = registerSheet(page);
  const createMore = sheet.getByRole("switch", { name: t("register.createMore"), exact: true });
  if (next !== null && await createMore.isChecked() !== next) await c.click(createMore);
  await c.click(await registerCommit(page));
}

/** The receipt a registration leaves (over the form while it goes on, on the roster once it closes). */
export const receiptOf = (page: Page, name: string) => page.getByRole("status").filter({ hasText: new RegExp(`${name}.* 등록했습니다 · 사번 `) }).first();

/**
 * Opens the record of the person a receipt names, through the receipt's own link (a person starting later is not on the default
 * roster, so a 사번 search there finds nobody), and checks it is the 사번 the receipt shows.
 */
export async function openRegistered(page: Page, name: string, number?: string) {
  const receipt = receiptOf(page, name);
  const n = number ?? (await receipt.textContent())!.match(/사번 ([\w-]+)/)![1]!;
  await receipt.getByRole("link", { name: "인사카드 열기" }).click();
  // The record's head (the card shows the 사번 beside the name, outside the h1).
  await expect(page.getByRole("heading", { level: 1 }).locator("..")).toContainText(n, { timeout: 15_000 });
}
