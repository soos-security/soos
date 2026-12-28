// RPW2: the state, the battery, the attempts and the times offline of the synthetic scenes of the
// fixture server, on every engine (matrix RPW2, ADR 2026-10-13 browser support policy). Since GitHub
// #921 they are on two tabs: PC and Activity.
import {
  test,
  expect,
  openApp,
  openTab,
  fulfillJson,
  ensureWebAuthnSurface,
  TAILNET_AUTH_STATE,
} from "../fixtures.mjs";

test.describe("locked scene with alerts", () => {
  test.use({ scene: "locked-alerts" });

  test("status card shows the locked state and the idle session", async ({ page, app }) => {
    await ensureWebAuthnSurface(page);
    await openApp(page, app);
    await expect(page.locator("#state")).toHaveText("Locked");
    await expect(page.locator("#state")).toHaveAttribute("data-state", "locked");
    await expect(page.locator(".stat-tile")).toHaveAttribute("data-state", "locked");
    await expect(page.locator("#activity")).toHaveText("Active session, idle for 12 min");
    await expect(page.locator("#updated")).toHaveText(/^Updated \d+ s ago$/);
    // A locked PC offers to unlock it, and nothing to lock.
    await expect(page.locator("#lock")).toBeHidden();
    await expect(page.locator("#lock")).toBeDisabled();
    await expect(page.locator("#unlock")).toBeVisible();
    await expect(page.locator("#unlock")).toBeEnabled();
  });

  test("the letters of the design come from the PC", async ({ page, app }) => {
    await openApp(page, app);
    await expect
      .poll(() => page.evaluate(() => [...document.fonts].map((face) => face.status)))
      .toEqual(["loaded"]);
  });

  test("battery line comes from the event stream", async ({ page, app }) => {
    await openApp(page, app);
    await expect(page.locator(".battery")).toBeVisible();
    await expect(page.locator(".battery-figure")).toHaveText("Battery of the PC: 64%");
    await expect(page.locator(".battery-word")).toHaveText("On battery");
    await expect(page.locator(".battery-cell")).toHaveAttribute("data-level", "64");
  });

  test("alerts card lists the failed passwords", async ({ page, app }) => {
    await openApp(page, app);
    const tile = page.locator("section.attempts");
    await expect(tile).toBeVisible();
    await expect(tile).toHaveClass(/is-alert/);
    await expect(tile.locator(".attempts-title")).toHaveText("2 failed passwords");
    await expect(page.locator('nav.tabs [data-tab="activity"] .mark')).toHaveText(/^2/);
    // The tile leads to the answer.
    await tile.getByRole("button").click();
    const card = page.locator("#alerts");
    await expect(card).toBeVisible();
    await expect(card).toHaveClass(/is-alert/);
    await expect(page.locator("#alerts-summary")).toHaveText("2 wrong passwords");
    await expect(page.locator("#alerts-coverage")).toHaveText(
      /^The last one at .+, .+\. The PC is locked now\.$/,
    );
    const lines = page.locator('section.thread li[data-kind="attempt"]');
    await expect(lines).toHaveCount(1);
    await expect(lines.locator("b")).toHaveText("2 wrong passwords");
    await expect(lines.locator(".line-count")).toHaveText("2");
    await expect(lines.locator(".detail")).toHaveText(/, your account$/);
    await expect(page.locator("#alerts-ack")).toBeVisible();
    await expect(page.locator(".answer-lock")).toBeHidden();
  });

  test("offline history card lists both periods, newest first", async ({ page, app }) => {
    await openApp(page, app);
    await openTab(page, "activity");
    const thread = page.locator("section.thread");
    await expect(thread).toBeVisible();
    // Everything is in one thread: today, then yesterday.
    const today = thread.locator(".day").nth(0);
    await expect(today.locator("h2")).toHaveText("Today");
    await expect(today.locator("li")).toHaveCount(2);
    await expect(today.locator("li").nth(0)).toHaveAttribute("data-kind", "attempt");
    await expect(today.locator("li").nth(1).locator("b")).toHaveText("Network lost");
    await expect(today.locator("li").nth(1).locator(".detail")).toHaveText(/^Until .+, 12 min$/);
    const yesterday = thread.locator(".day").nth(1);
    await expect(yesterday.locator("h2")).toHaveText("Yesterday");
    await expect(yesterday.locator("li")).toHaveCount(1);
    await expect(yesterday.locator("li b")).toHaveText("Shut down or crashed");
    await expect(yesterday.locator("li .detail")).toHaveText(/^Until .+, 40 min$/);
    await expect(thread.locator(".day").nth(2)).toBeHidden();
  });
});

test.describe("unlocked scene", () => {
  test.use({ scene: "unlocked" });

  test("status, battery, alerts and offline cards", async ({ page, app }) => {
    await openApp(page, app);
    await expect(page.locator("#state")).toHaveText("Unlocked");
    await expect(page.locator(".stat-tile")).toHaveAttribute("data-state", "unlocked");
    await expect(page.locator("#activity")).toHaveText("Active session");
    await expect(page.locator("#lock")).toBeEnabled();
    await expect(page.locator("#unlock")).toBeHidden();
    await expect(page.locator(".battery-figure")).toHaveText("Battery of the PC: 82%");
    await expect(page.locator(".battery-word")).toHaveText("Charging");
    await expect(page.locator(".attempts-title")).toHaveText("All quiet");
    await expect(page.locator('nav.tabs [data-tab="activity"] .mark')).toBeHidden();
    await openTab(page, "activity");
    await expect(page.locator("#alerts-summary")).toHaveText("Nothing to report");
    await expect(page.locator("#alerts-coverage")).toHaveText(
      "No failed password to look at. The PC is unlocked now.",
    );
    await expect(page.locator('section.thread li[data-kind="attempt"]')).toHaveCount(0);
    await expect(page.locator("#alerts-ack")).toBeHidden();
    const lines = page.locator("section.thread li");
    await expect(lines).toHaveCount(1);
    await expect(lines.locator("b")).toHaveText("Asleep");
    await expect(lines.locator(".detail")).toHaveText(/^Until .+, 8 h$/);
  });
});

// PHI5: a question does not wait behind a hidden page, and a lock is asked for once.
test("a hidden page closes the question and sends nothing", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await page.addInitScript(() => {
    let state = "visible";
    Object.defineProperty(Document.prototype, "visibilityState", { configurable: true, get: () => state });
    window.soosShow = (next) => {
      state = next;
      document.dispatchEvent(new Event("visibilitychange"));
    };
  });
  await fulfillJson(page, "/api/auth/state", TAILNET_AUTH_STATE);
  const posts = [];
  page.on("request", (request) => {
    if (request.method() === "POST") {
      posts.push(request.url());
    }
  });
  await openApp(page, app);
  await openTab(page, "protect");
  await page.getByRole("button", { name: "Lost mode" }).click();
  await page.getByRole("button", { name: "Turn on lost mode" }).click();
  await expect(page.locator("dialog.ask")).toBeVisible();
  await page.evaluate(() => window.soosShow("hidden"));
  await expect(page.locator("dialog.ask")).toBeHidden();
  await page.evaluate(() => window.soosShow("visible"));
  await expect(page.locator("dialog.ask")).toBeHidden();
  expect(posts).toEqual([]);
});

test("the lock is asked for once from another tab", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await fulfillJson(page, "/api/auth/state", TAILNET_AUTH_STATE);
  await openApp(page, app);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  let asked = 0;
  await page.route("**/api/lock", (route) => {
    asked += 1;
    return route.fulfill({ status: 202, contentType: "application/json", body: '{"result":"requested"}' });
  });
  await openTab(page, "live");
  const button = page.locator(".lock-for-view");
  // Two presses of a person at the same place, then the time of a second request.
  await button.dblclick();
  await expect(button).toBeDisabled();
  await expect.poll(() => asked).toBe(1);
  await page.waitForTimeout(500);
  expect(asked).toBe(1);
});
