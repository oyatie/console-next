import { expect, test, type Page } from "@playwright/test";
import { loadCatalog } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { go, kstDate, option } from "../flows";
import { box } from "../structure-flows";
import { registerAt, setName } from "../helpers/entity";
import { fillDate } from "../sheet";
import { FACTS, ROSTER_FACTS, type Fact, type Surface } from "./facts";
import { NAMES, andReread, control, openCard, pageUrl, soloWorld } from "./world";


type World = Awaited<ReturnType<typeof soloWorld>>;
/** `before` sets the old value where the world has none; `place` is the workplace's name once the edit is made. */
type Edit = { old: (w: World) => string; next: string; run: (w: World) => Promise<void>; before?: (w: World) => Promise<void>; place?: string };

/** Two people in a department under the workplace: neither is listed among its direct members, so only the head row names them. */
const HEADS = { before: "박선임", after: "이후임" } as const;

/** Appoints `name` the workplace's 사업장장 from the org chart's side panel. */
async function appointHead(w: World, name: string) {
  await go(w.admin, "/org");
  await box(w.admin, NAMES.workplace).click();
  await w.admin.getByRole("complementary").getByRole("button", { name: /^사업장장 (입력|수정)$/ }).click();
  const sheet = w.admin.getByRole("dialog", { name: "사업장장 지정" });
  await sheet.getByRole("combobox", { name: "사업장장" }).fill(name);
  await w.admin.getByRole("option", { name: new RegExp(`^${name}`) }).click();
  await loadCatalog("ko");
  await sheet.getByRole("button", { name: commitLabel({ kind: "orgHead", mode: "assign" }), exact: true }).click();
  await expect(sheet).toBeHidden({ timeout: 15_000 });
}

type RosterEditor = "pick" | "date" | "text";

async function quickEdit(w: World, label: string, editor: RosterEditor, value: string) {
  const personal = w.admin.getByRole("region", { name: "인적사항" });
  await personal.getByRole("button", { name: `${label} 수정`, exact: true }).click();
  await andReread(w.admin, `/employees/${w.personId}/personal-facts`, async () => {
    if (editor === "date") return fillDate(personal, value, label);
    if (editor === "pick") {
      await personal.getByRole("combobox", { name: label }).fill(value);
      await w.admin.getByRole("option", { name: value }).click();
    } else {
      const input = personal.getByRole("textbox", { name: label, exact: true });
      await input.fill(value);
      await input.press("Enter");
    }
  });
  await expect(personal).toContainText(value);
}

const rosterEdits: Record<string, [RosterEditor, string, string]> = {
  "employee.residence_status": ["pick", "E-7", "E-9"],
  "employee.residence_end_date": ["date", "2028-02-05", "2029-03-04"],
  "employee.first_hire_date": ["date", "2018-02-05", "2019-03-04"],
  "employee.leave_base_date": ["date", "2020-04-10", "2021-05-12"],
  "employee.leave_settlement_basis": ["pick", "입사일 기준", "회계연도 기준"],
  "employee.work_arrangement": ["pick", "통상", "교대"],
  "employee.qualifications": ["text", "지게차운전기능사", "전기기능사"],
  "employee.severance_interim_date": ["date", "2022-06-15", "2023-07-19"],
};

const EDITS: Record<string, Edit> = {
  "legal_entity.name": {
    old: (w) => `주식회사 ${w.company}`,
    next: "주식회사 누리테크",
    run: async (w) => {
      await go(w.admin, pageUrl(w, "entity"));
      await control(w.admin, { role: "tab", name: "사업자등록증", prefix: true }).click();
      await setName(w.admin, "법인명(단체명)", "주식회사 누리테크");
    },
  },
  "legal_entity.short_name": {
    old: () => "온새",
    next: "다온",
    run: async (w) => {
      await go(w.admin, pageUrl(w, "entity"));
      await control(w.admin, { role: "tab", name: "개요", exact: true }).click();
      await setName(w.admin, "약칭", "다온");
    },
  },
  "legal_entity.english_name": {
    old: () => "Gaon Corp.",
    next: "Daon Tech Ltd.",
    run: async (w) => {
      await go(w.admin, pageUrl(w, "entity"));
      await control(w.admin, { role: "tab", name: "개요", exact: true }).click();
      await setName(w.admin, "영문명", "Daon Tech Ltd.");
    },
  },
  "workplace.name": {
    old: () => NAMES.workplace,
    next: "가람허브",
    place: "가람허브",
    run: async (w) => {
      await go(w.admin, "/org");
      await box(w.admin, NAMES.workplace).click();
      await w.admin.getByRole("button", { name: "사업장 이름 수정", exact: true }).click();
      const sheet = w.admin.getByRole("dialog", { name: "사업장 이름 수정" });
      await sheet.getByRole("textbox", { name: /^사업장 이름/ }).fill("가람허브");
      // Setup fixes the name as entered; an operating tenant dates it and asks why.
      if (w.live) {
        await sheet.getByLabel("적용일").fill(kstDate());
        await option(w.admin, "변경 사유", "이름 변경").click();
      } else await expect(sheet.getByLabel("적용일")).toHaveCount(0);
      await sheet.getByRole("button", { name: "변경 저장" }).click();
      await expect(sheet).toBeHidden({ timeout: 15_000 });
    },
  },
  "workplace.head": {
    old: () => HEADS.before,
    next: HEADS.after,
    before: async (w) => {
      await registerAt(w.admin, HEADS.before, w.company, NAMES.dept, "010-2222-0101");
      await registerAt(w.admin, HEADS.after, w.company, NAMES.dept, "010-2222-0102");
      await appointHead(w, HEADS.before);
    },
    run: (w) => appointHead(w, HEADS.after),
  },
  "employee.emergency_contact": {
    old: () => NAMES.contact,
    next: "형제자매 홍••",
    run: async (w) => {
      await openCard(w);
      await w.admin.getByRole("button", { name: `비상연락처 ${NAMES.contact} 수정` }).click();
      const sheet = w.admin.getByRole("dialog", { name: "비상연락처 수정" });
      await sheet.getByRole("combobox", { name: /^관계/ }).selectOption({ label: "형제자매" });
      // dcb1aad9ae requires confirming notice on every emergency-contact write.
      await sheet.getByRole("checkbox").check();
      await sheet.getByRole("button", { name: "인사 정보 1명 정정" }).click();
      await expect(sheet).toBeHidden();
    },
  },
  "employee.record_section": {
    old: () => NAMES.school,
    next: "한빛여자고등학교",
    run: async (w) => {
      await openCard(w);
      await w.admin.getByRole("button", { name: `${NAMES.school} 수정` }).click();
      const row = w.admin.getByRole("group", { name: "학력 줄 수정" });
      await row.getByRole("textbox", { name: "학교" }).fill("한빛여자고등학교");
      const why = row.getByRole("combobox", { name: /왜 정정합니까/ });
      // Setup asks no why: the server records its own.
      if (w.live) await why.selectOption({ label: "입력 실수" });
      else await expect(why).toHaveCount(0);
      await row.getByRole("button", { name: "정정 기록" }).click();
      await expect(row).toBeHidden();
    },
  },
};

/** The region a surface reads. */
const regionOf = (page: Page, s: Surface) => {
  const r = s.region!;
  return r.name ? page.getByRole(r.role, { name: r.name }).first() : page.getByRole(r.role).first();
};

/** The region's text without the history inside it (it keeps the old value on purpose). */
async function shown(page: Page, s: Surface) {
  return regionOf(page, s).evaluate((el) => {
    const copy = el.cloneNode(true) as HTMLElement;
    copy.querySelectorAll('#wp-history, [id^="wh-"], section[aria-labelledby^="wh-"], [role="dialog"]').forEach((x) => x.remove());
    return copy.textContent ?? "";
  });
}

/** Every surface of `fact` against `e`, in the app or after a reload; the failures, each naming its surface. */
async function verify(w: World, fact: Fact, e: Pick<Edit, "old" | "next" | "place">, reload: boolean) {
  const failures: string[] = [];
  for (const s of fact.surfaces) {
    await w.admin.keyboard.press("Escape");
    if (reload) await w.admin.goto(pageUrl(w, s.page));
    else await go(w.admin, pageUrl(w, s.page));
    for (const step of s.via ?? []) await control(w.admin, { ...step, name: step.name.replace("{workplace}", e.place ?? NAMES.workplace) }).click();
    if (s.type) await w.admin.getByRole("combobox", { name: s.type.combobox }).fill(s.type.text);
    // The page is on screen first (a cold load under a busy host takes its own time); then the new value arrives within
    // 10 s (in place, or from the read the visit makes), and the old one must be gone.
    await regionOf(w.admin, s).waitFor({ timeout: 30_000 });
    const text = await expect.poll(() => shown(w.admin, s), { timeout: 10_000 }).toContain(e.next).then(() => shown(w.admin, s), () => null);
    if (text === null) failures.push(`${s.name}: 「${e.next}」 not shown${reload ? " after a reload" : ""}`);
    else if (text.includes(e.old(w))) failures.push(`${s.name}: still shows 「${e.old(w)}」${reload ? " after a reload" : ""}`);
  }
  return failures;
}

for (const live of [false, true]) {
  test(`roster facts on the card show only the new values: ${live ? "live tenant" : "setup phase"}`, { tag: "@record-actions" }, async ({ browser }) => {
    test.setTimeout(300_000);
    const w = await soloWorld(browser, live ? "ra-roster-live" : "ra-roster", "누리상사", live);
    try {
      await openCard(w);
      // Residence status requires a foreign nationality.
      await quickEdit(w, "국적 · 신분증", "pick", "VN");
      for (const fact of ROSTER_FACTS) {
        const [editor, old, next] = rosterEdits[fact.id]!;
        await quickEdit(w, fact.label, editor, old);
        await quickEdit(w, fact.label, editor, next);
        expect(await verify(w, fact, { old: () => old, next }, false)).toEqual([]);
      }
      await w.admin.reload();
      for (const fact of ROSTER_FACTS) {
        const [, old, next] = rosterEdits[fact.id]!;
        expect(await verify(w, fact, { old: () => old, next }, false)).toEqual([]);
      }
    } finally {
      await w.admin.context().close();
    }
  });

  for (const fact of FACTS.filter((f) => !ROSTER_FACTS.includes(f))) {
    test(`every surface of ${fact.id} shows the new value and never the old: ${live ? "live tenant" : "setup phase"}`, { tag: "@record-actions" }, async ({ browser }) => {
      test.setTimeout(180_000 + fact.surfaces.length * 80_000);
      const slug = `ra-prop-${fact.id.replace(/[._]/g, "-")}${live ? "-live" : ""}`;
      const w = await soloWorld(browser, slug, live ? "한결상사" : "가온상사", live, { seed: fact.id.startsWith("employee."), dept: fact.id === "workplace.head" });
      try {
        const e = EDITS[fact.id];
        expect(e, `facts.ts ${fact.id} has no edit in this harness`).toBeDefined();
        if (fact.id === "legal_entity.short_name" || fact.id === "legal_entity.english_name") {
          await go(w.admin, pageUrl(w, "entity"));
          await control(w.admin, { role: "tab", name: "개요", exact: true }).click();
          await setName(w.admin, fact.label, e!.old(w));
        }
        await e!.before?.(w);
        await e!.run(w);
        expect([...(await verify(w, fact, e!, false)), ...(await verify(w, fact, e!, true))]).toEqual([]);
      } finally {
        await w.admin.context().close();
      }
    });
  }
}

for (const id of ["workplace.name", "legal_entity.name"]) {
  test(`planted: a surface reading a cached copy of ${id} fails the harness`, { tag: "@record-actions" }, async ({ browser }) => {
    test.setTimeout(240_000);
    const w = await soloWorld(browser, `ra-prop-plant-${id.replace(/[._]/g, "-")}`, "다온상사", false);
    try {
      const fact = FACTS.find((f) => f.id === id)!;
      const e = EDITS[id]!;
      // Every GET answers from a copy that never takes the new name (a stale cache, a copied fact).
      await w.admin.route("**/api/v1/**", async (route) => {
        if (route.request().method() !== "GET") return route.fallback();
        const res = await route.fetch();
        await route.fulfill({ response: res, body: (await res.text()).replaceAll(e.next, e.old(w)) });
      });
      await e.run(w);
      const failures = await verify(w, { ...fact, surfaces: fact.surfaces.filter((s) => s.page === "entity" && s.via) }, e, false);
      expect(failures.length, failures.join("\n")).toBeGreaterThan(0);
    } finally {
      await w.admin.context().close();
    }
  });
}
