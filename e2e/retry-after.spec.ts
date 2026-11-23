import { expect, test } from "@playwright/test";

// TS-28: a shed (503) or rate-limited (429) command says when to try again, in words, and is never retried behind
// the user's back (no retry storm into an overloaded server); the user's own retry is the next request.
const REDEEM = "**/api/v1/auth/otp/redeem";

test("sign-in shows the server’s retry interval and waits for the person to submit again", { tag: "@negative" }, async ({ page }) => {
  await page.clock.install();
  let posts = 0;
  await page.route(REDEEM, (r) => {
    posts++;
    return r.fulfill({ status: 429, headers: { "retry-after": "30", "content-type": "application/json" }, body: JSON.stringify({ error: { code: "rate_limited", message: "요청이 너무 많습니다." } }) });
  });
  await page.goto("/login");
  await page.locator("summary").filter({ hasText: "처음이면 일회용 코드" }).click();
  await page.getByLabel("일회용 코드").fill("ABCDEFGH");
  await page.getByRole("button", { name: "코드로 로그인" }).click();
  await expect(page.getByRole("alert")).toContainText("30초 뒤에 다시 시도하십시오");
  await page.clock.fastForward(31_000);
  expect(posts).toBe(1);

  // Both the API's overload envelope and a proxy's empty 503 carry the wait.
  for (const { seconds, payload } of [
    { seconds: 2, payload: { json: { error: { code: "unavailable", message: "service temporarily unavailable" } } } },
    { seconds: 3, payload: { body: "" } },
  ]) {
    await page.unrouteAll();
    await page.route(REDEEM, (route) => {
      posts++;
      return route.fulfill({ status: 503, headers: { "retry-after": String(seconds) }, ...payload });
    });
    const before = posts;
    await page.getByRole("button", { name: "코드로 로그인" }).click();
    await expect(page.getByRole("alert")).toContainText(`${seconds}초 뒤에 다시 시도하십시오`);
    await page.clock.fastForward((seconds + 1) * 1_000);
    expect(posts).toBe(before + 1);
  }
});
