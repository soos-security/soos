// ATW3 (GitHub #735, spec AI/architect_spec_android_twa.md §3.1 steps 2 and 3): the QR code of
// `soos-remote phone` opens `/#enroll=<code>`. The page pre-fills the enrollment code, drops the
// fragment with history.replaceState, never offers the feature tour on that landing, and shows
// an "Open in the soos app" intent link naming the package, carrying the origin and no code,
// with the APK download as the browser fallback. Over Funnel without a session the page shows
// the sign-in screen with the hint to connect Tailscale. The auth state is a synthetic body
// fulfilled in the browser.
import {
  test,
  expect,
  openApp,
  fulfillJson,
  ensureWebAuthnSurface,
  SIGN_IN_AUTH_STATE,
  appText,
} from "../fixtures.mjs";

// A tailnet visit where enrollment is open (the shape of AuthStateView).
const TAILNET_ENROLL_STATE = {
  mode: "tailnet",
  authenticated: true,
  passkeys: true,
  unlock_enabled: true,
  enrollment: true,
};
const CODE = "ABCDE-FGHJK";
const OPEN_IN_APP_TEXT = "Open in the soos app";
const FUNNEL_HINT_TEXT = "Connect Tailscale on this phone, then scan again";

// The intent link of spec §3.1 step 3 for the page's own origin.
function intentLink(origin) {
  return (
    "intent://pair?origin=" +
    encodeURIComponent(origin) +
    "#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=" +
    encodeURIComponent(appText("ANDROID_APK_URL")) +
    ";end"
  );
}

// Counts the history API calls before any page script runs.
async function recordHistory(page) {
  await page.addInitScript(() => {
    const record = { replace: 0, push: 0 };
    window.soosHistoryRecord = record;
    const replace = window.history.replaceState.bind(window.history);
    const push = window.history.pushState.bind(window.history);
    window.history.replaceState = (...args) => {
      record.replace += 1;
      return replace(...args);
    };
    window.history.pushState = (...args) => {
      record.push += 1;
      return push(...args);
    };
  });
}

test("an enroll link pre-fills the code, drops the fragment and offers no tour", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await recordHistory(page);
  await fulfillJson(page, "/api/auth/state", TAILNET_ENROLL_STATE);
  await openApp(page, app, { tourSeen: false, hash: `#enroll=${CODE}` });
  await expect(page.locator("#enroll")).toBeVisible();
  await expect(page.locator("#enroll-code")).toHaveValue(CODE);
  await expect.poll(() => page.evaluate(() => window.location.hash)).toBe("");
  expect(page.url()).not.toContain("enroll");
  expect(page.url()).not.toContain(CODE);
  // The fragment is replaced in place, never pushed as a new entry.
  const history = await page.evaluate(() => window.soosHistoryRecord);
  expect(history.push).toBe(0);
  expect(history.replace).toBeGreaterThanOrEqual(1);
  await expect(page.locator("section.tour")).toBeHidden();
  // The tour is not marked as seen either: it is only not offered on this landing.
  expect(await page.evaluate(() => Object.keys(window.localStorage))).toEqual([]);
});

test("an enroll link shows the Open in the soos app intent link", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await fulfillJson(page, "/api/auth/state", TAILNET_ENROLL_STATE);
  await openApp(page, app, { tourSeen: false, hash: `#enroll=${CODE}` });
  const link = page.getByRole("link", { name: OPEN_IN_APP_TEXT });
  await expect(link).toBeVisible();
  const origin = new URL(app.url).origin;
  await expect(link).toHaveAttribute("href", intentLink(origin));
  const href = await link.getAttribute("href");
  expect(href).not.toContain(CODE);
  expect(href).not.toContain("enroll");
  expect(href.match(/S\.browser_fallback_url=([^;]*);/)[1]).toBe(
    encodeURIComponent(appText("ANDROID_APK_URL")),
  );
  expect(appText("ANDROID_APK_URL").endsWith("/releases/latest/download/soos-android.apk")).toBe(true);
});

test("without an enroll link no intent link is shown", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await fulfillJson(page, "/api/auth/state", TAILNET_ENROLL_STATE);
  await openApp(page, app);
  await expect(page.locator("#enroll")).toBeVisible();
  await expect(page.locator("#enroll-code")).toHaveValue("");
  await expect(page.getByRole("link", { name: OPEN_IN_APP_TEXT })).toHaveCount(0);
  await expect(page.getByText(FUNNEL_HINT_TEXT)).toHaveCount(0);
});

test("an enroll link over Funnel shows the sign-in screen with the Tailscale hint", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await fulfillJson(page, "/api/auth/state", SIGN_IN_AUTH_STATE);
  await openApp(page, app, { tourSeen: false, hash: `#enroll=${CODE}` });
  await expect(page.locator("#login")).toBeVisible();
  await expect(page.getByText(FUNNEL_HINT_TEXT)).toBeVisible();
  await expect.poll(() => page.evaluate(() => window.location.hash)).toBe("");
  expect(page.url()).not.toContain(CODE);
  await expect(page.locator("#enroll")).toBeHidden();
  await expect(page.locator("section.tour")).toBeHidden();
});

// Records every request of the page: method, URL and body.
function recordRequests(page) {
  const requests = [];
  page.on("request", (request) => {
    requests.push({ method: request.method(), url: request.url(), body: request.postData() || "" });
  });
  return requests;
}

// T8 (auditor C9, C10): a hostile, empty or oversized fragment is dropped and never pre-filled
// or rendered.
test("a malformed enroll fragment is dropped and never pre-filled", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await recordHistory(page);
  await fulfillJson(page, "/api/auth/state", TAILNET_ENROLL_STATE);
  await page.addInitScript(() => {
    window.soosInjected = 0;
  });
  for (const value of [
    "<img src=x onerror=\"window.soosInjected=1\">",
    "",
    "A".repeat(10240),
    "ABCDE-FGHJK&x=1",
    "ABCDE FGHJK",
  ]) {
    // A fresh document each time (a same-document fragment change would not rerun app.js).
    await page.goto("about:blank");
    await openApp(page, app, { tourSeen: false, hash: `#enroll=${encodeURIComponent(value)}` });
    await expect(page.locator("#enroll")).toBeVisible();
    await expect.poll(() => page.evaluate(() => window.location.hash)).toBe("");
    await expect(page.locator("#enroll-code")).toHaveValue("");
    await expect(page.locator("img[src='x']")).toHaveCount(0);
    expect(await page.evaluate(() => window.soosInjected)).toBe(0);
    const history = await page.evaluate(() => window.soosHistoryRecord);
    expect(history.push).toBe(0);
  }
});

// T9 (auditor C10): the landing sends no request carrying the code and submits nothing; over
// Funnel the code reaches no storage and the fragment is replaced, never pushed.
test("an enroll landing sends no request with the code and stores nothing", async ({ page, app }) => {
  await ensureWebAuthnSurface(page);
  await recordHistory(page);
  await fulfillJson(page, "/api/auth/state", TAILNET_ENROLL_STATE);
  const requests = recordRequests(page);
  await openApp(page, app, { tourSeen: false, hash: `#enroll=${CODE}` });
  await expect(page.locator("#enroll-code")).toHaveValue(CODE);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  for (const request of requests) {
    expect(request.url).not.toContain(CODE);
    expect(request.body).not.toContain(CODE);
    expect(request.method, request.url).not.toBe("POST");
  }
  expect(requests.some((request) => request.url.includes("/api/auth/register"))).toBe(false);
  expect(await page.evaluate(() => Object.keys(window.sessionStorage))).toEqual([]);

  const funnel = await page.context().newPage();
  await ensureWebAuthnSurface(funnel);
  await recordHistory(funnel);
  await fulfillJson(funnel, "/api/auth/state", SIGN_IN_AUTH_STATE);
  const funnelRequests = recordRequests(funnel);
  await openApp(funnel, app, { tourSeen: false, hash: `#enroll=${CODE}` });
  await expect(funnel.locator("#login")).toBeVisible();
  await expect.poll(() => funnel.evaluate(() => window.location.hash)).toBe("");
  const history = await funnel.evaluate(() => window.soosHistoryRecord);
  expect(history.push).toBe(0);
  expect(history.replace).toBeGreaterThanOrEqual(1);
  expect(await funnel.evaluate(() => Object.keys(window.localStorage))).toEqual([]);
  expect(await funnel.evaluate(() => Object.keys(window.sessionStorage))).toEqual([]);
  for (const request of funnelRequests) {
    expect(request.url).not.toContain(CODE);
    expect(request.body).not.toContain(CODE);
  }
  await funnel.close();
});
