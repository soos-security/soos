// RPW4: motion follows prefers-reduced-motion on every engine (matrix RPW4; ADR 2026-10-13
// "Motion System for soos-gui and soos-remote" item 6): with reduce, no element animates or
// transitions; without it, the buttons transition, and nothing moves by itself (GitHub #921).
import {
  test,
  expect,
  openApp,
  openTab,
  fulfillJson,
  ensureWebAuthnSurface,
  TAILNET_AUTH_STATE,
} from "../fixtures.mjs";

// Every element whose computed animation or transition is not neutral.
function movingElements() {
  const moving = [];
  for (const node of document.querySelectorAll("*")) {
    const style = window.getComputedStyle(node);
    const animated = style.animationName.split(",").some((n) => n.trim() !== "none");
    const transitioned = style.transitionDuration
      .split(",")
      .some((d) => Number.parseFloat(d) !== 0);
    if (animated || transitioned) {
      moving.push(`${node.tagName.toLowerCase()}#${node.id}.${node.className}`);
    }
  }
  return moving;
}

test.describe("reduced motion", () => {
  test.use({ reducedMotion: "reduce" });

  test("no element animates or transitions", async ({ page, app }) => {
    await openApp(page, app);
    await expect(page.locator("#state")).toHaveText("Unlocked");
    expect(await page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches)).toBe(true);
    expect(await page.evaluate(movingElements)).toEqual([]);
    // The change of page, and a row that opens, are immediate.
    for (const name of ["live", "protect", "activity", "settings", "pc"]) {
      await openTab(page, name);
      expect(await page.evaluate(() => document.getAnimations().length), name).toBe(0);
    }
  });
});

test.describe("full motion", () => {
  test.use({ reducedMotion: "no-preference" });

  test("the buttons transition and nothing moves by itself", async ({ page, app }) => {
    await openApp(page, app);
    await expect(page.locator("#state")).toHaveText("Unlocked");
    // Once the curtain is gone, no keyframes run anywhere: only a wait has them.
    await expect(page.locator("html")).not.toHaveAttribute("data-curtain", /.*/, { timeout: 13000 });
    const looping = await page.evaluate(() =>
      Array.from(document.querySelectorAll("*")).filter(
        (n) => getComputedStyle(n).animationName !== "none",
      ).length,
    );
    expect(looping).toBe(0);
    const lock = await page
      .locator("#lock")
      .evaluate((n) => getComputedStyle(n).transitionDuration);
    expect(lock.split(",").some((d) => Number.parseFloat(d) > 0)).toBe(true);
  });

  // PTR-S7: with motion the other page opens 100 ms after the press; the focus waits for it.
  test("a row that leads to another tab moves the focus and shows the place", async ({ page, app }) => {
    await page.setViewportSize({ width: 320, height: 568 });
    await ensureWebAuthnSurface(page);
    await fulfillJson(page, "/api/auth/state", TAILNET_AUTH_STATE);
    await openApp(page, app);
    await expect(page.locator("html")).not.toHaveAttribute("data-curtain", /.*/, { timeout: 13000 });
    await openTab(page, "settings");
    await page.locator(".guide-open").click();
    const guide = page.locator("dialog.guide");
    const access = guide.locator("details", { has: page.locator('[data-show="ring"]') });
    await access.locator("summary").click();
    await access.locator('[data-show="ring"]').click();
    const ring = page.locator("section.ring");
    await expect(ring).toBeFocused();
    await expect(ring).toHaveClass(/is-open/);
    await expect(ring.locator(".row")).toBeInViewport();
  });
});
