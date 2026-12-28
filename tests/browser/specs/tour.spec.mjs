// RPW3: the phone tour opens once on a fresh profile, is remembered after Skip, and with a
// blocked storage it simply shows again without a page error (matrix RPW3; ADR 2026-10-17). Since
// GitHub #921 it is a sheet of four pages, opened again from Settings.
import {
  test,
  expect,
  openApp,
  openTab,
  blockStorage,
  TOUR_STORAGE_KEY,
  TOUR_STORAGE_SEEN,
} from "../fixtures.mjs";

const TOUR = "dialog.tour";
const FIRST_TITLE = "Your PC, in your pocket";

test("the tour shows once, then is remembered", async ({ page, app }) => {
  await openApp(page, app, { tourSeen: false });
  const tour = page.locator(TOUR);
  await expect(tour).toBeVisible();
  await expect(tour.locator("h2")).toHaveText(FIRST_TITLE);
  await tour.getByRole("button", { name: "Skip" }).click();
  await expect(tour).toBeHidden();
  expect(await page.evaluate((key) => window.localStorage.getItem(key), TOUR_STORAGE_KEY)).toBe(
    TOUR_STORAGE_SEEN,
  );
  // Skip writes the fixed flag and no other storage key.
  expect(await page.evaluate(() => Object.keys(window.localStorage))).toEqual([TOUR_STORAGE_KEY]);
  await page.reload();
  await expect(page.locator("#state")).toHaveText("Unlocked");
  await expect(page.locator(TOUR)).toBeHidden();
  // The row of Settings still reopens it on demand.
  await openTab(page, "settings");
  await page.getByRole("button", { name: "Discover soos" }).click();
  await expect(page.locator(TOUR)).toBeVisible();
});

test("with a blocked storage the tour shows again after a reload", async ({ page, app }) => {
  await blockStorage(page);
  await openApp(page, app, { tourSeen: false });
  const tour = page.locator(TOUR);
  await expect(tour).toBeVisible();
  await tour.getByRole("button", { name: "Skip" }).click();
  await expect(tour).toBeHidden();
  await page.reload();
  await expect(page.locator("#state")).toHaveText("Unlocked");
  await expect(page.locator(TOUR)).toBeVisible();
  await expect(page.locator(`${TOUR} h2`)).toHaveText(FIRST_TITLE);
});

test("the four pages end with Start, and Escape leaves at any time", async ({ page, app }) => {
  await openApp(page, app, { tourSeen: false });
  const tour = page.locator(TOUR);
  await expect(tour).toBeVisible();
  for (const title of ["Unlock it from your phone", "Find it, protect it", "You decide"]) {
    await tour.getByRole("button", { name: "Next" }).click();
    await expect(tour.locator("h2")).toHaveText(title);
  }
  await expect(tour.getByRole("button", { name: "Start" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(tour).toBeHidden();
  expect(await page.evaluate((key) => window.localStorage.getItem(key), TOUR_STORAGE_KEY)).toBe(
    TOUR_STORAGE_SEEN,
  );
});

test("the guide says what each function does and leads to it", async ({ page, app }) => {
  await openApp(page, app);
  await openTab(page, "settings");
  await page.getByRole("button", { name: "What each function does" }).click();
  const guide = page.locator("dialog.guide");
  await expect(guide).toBeVisible();
  await expect(guide.locator("details")).toHaveCount(9);
  const ring = guide.locator("details", { has: page.locator('[data-show="ring"]') });
  await ring.locator("summary").click();
  await expect(ring.getByText(/^Off: /)).toBeVisible();
  await ring.getByRole("button", { name: "Show it" }).click();
  await expect(guide).toBeHidden();
  await expect(page.locator('.panel[data-panel="protect"]')).toHaveClass(/is-open/);
  await expect(page.locator("section.ring")).toBeFocused();
});
