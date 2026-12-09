// BRV8–BRV11: the web start-up brand reveal (GitHub #709 PR 3; ADR 2026-12-07 "Start-Up Brand
// Reveal (V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App"; Docs/UI_MOTION.md
// section 12; architect spec AI/architect_spec_brand_reveal.md 3.8 and notes N1–N6 of
// AI/plan_evaluator_report.md round 2). Every engine: the overlay covers the app at about 1 s and
// is gone within 12 s, the real state is written underneath, a click, a tap or a key skips it and
// never reaches the app (no POST /api/lock, the tour stays open and unseen), a hidden page, an
// exception or a stalled frame loop end it, reduced motion adds nothing, and no inline style is
// left on the cards. The page clock is frozen (Date); rAF and timers keep running in real time.
import { test, expect, openApp, TOUR_STORAGE_KEY } from "../fixtures.mjs";

const OVERLAY = "canvas.brand-reveal";
// Longer than the 12 s hard cap of reveal.js (REVEAL_HARD_CAP_S), with a margin for slow runners.
const REVEAL_END_TIMEOUT_MS = 13000;
// A skip removes the overlay at once, or after the 600 ms gesture bound (N3).
const SKIP_TIMEOUT_MS = 2000;
// Past the 600 ms gesture bound: a late synthetic click would have reached the app by then.
const AFTER_GESTURE_MS = 900;
// The step 12 blocks of N1.
const BLOCKS =
  "section.status > .stat-tile, section.status > .card, main.page > .card, section.tour";

test.use({ reducedMotion: "no-preference" });
test.setTimeout(45000);

// Every POST /api/lock the page sends.
function recordLocks(page) {
  const locks = [];
  page.on("request", (request) => {
    if (request.method() === "POST" && new URL(request.url()).pathname === "/api/lock") {
      locks.push(request.url());
    }
  });
  return locks;
}

// Console errors raised by reveal.js or by a blocked inline style (CSP).
function recordRevealErrors(page) {
  const errors = [];
  page.on("console", (message) => {
    if (message.type() !== "error") {
      return;
    }
    const where = message.location().url || "";
    const text = message.text();
    if (where.endsWith("/reveal.js") || text.includes("Content Security Policy")) {
      errors.push(text);
    }
  });
  return errors;
}

// Centre of an element in viewport coordinates.
async function centreOf(page, selector) {
  const box = await page.locator(selector).boundingBox();
  expect(box, `${selector} is laid out`).not.toBeNull();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

// Inline style and computed transform of every step 12 block.
function blockStyles(selector) {
  return Array.from(document.querySelectorAll(selector)).map((node) => ({
    block: `${node.tagName.toLowerCase()}.${node.className}`,
    style: node.getAttribute("style") || "",
    transform: getComputedStyle(node).transform,
  }));
}

test("the overlay covers the page at about one second and is gone within twelve seconds", async ({
  page,
  app,
}) => {
  await openApp(page, app);
  const overlay = page.locator(OVERLAY);
  await expect(overlay).toHaveCount(1);
  await expect(overlay).toHaveAttribute("aria-hidden", "true");
  expect(await overlay.getAttribute("id")).toBeNull();
  const look = await overlay.evaluate((node) => {
    const style = getComputedStyle(node);
    const rect = node.getBoundingClientRect();
    return {
      position: style.position,
      zIndex: Number.parseInt(style.zIndex, 10),
      covers:
        rect.left <= 0 &&
        rect.top <= 0 &&
        rect.right >= window.innerWidth &&
        rect.bottom >= window.innerHeight,
      maxPixels: node.width * node.height,
    };
  });
  expect(look.position).toBe("fixed");
  expect(look.zIndex).toBeGreaterThan(100);
  expect(look.covers).toBe(true);
  expect(look.maxPixels).toBeLessThanOrEqual(4500000);
  await page.waitForTimeout(1000);
  await expect(overlay).toHaveCount(1);
  await expect(overlay).toHaveCount(0, { timeout: REVEAL_END_TIMEOUT_MS });
});

test("the state is true while the overlay covers it", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  await expect(page.locator("#state")).toHaveAttribute("data-state", "unlocked");
  await expect(page.locator(OVERLAY)).toHaveCount(1);
});

test("a click on Lock now during the reveal skips it and sends no lock", async ({ page, app }) => {
  const locks = recordLocks(page);
  await openApp(page, app);
  await expect(page.locator("#lock")).toBeEnabled();
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  const { x, y } = await centreOf(page, "#lock");
  await page.mouse.click(x, y);
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await page.waitForTimeout(AFTER_GESTURE_MS);
  expect(locks).toEqual([]);
  await expect(page.locator("#lock")).not.toHaveClass(/is-pending/);
  await expect(page.locator("#state")).toHaveText("Unlocked");
});

test.describe("touch", () => {
  test.use({ hasTouch: true });

  test("a tap on Lock now during the reveal skips it and sends no lock", async ({ page, app }) => {
    const locks = recordLocks(page);
    await openApp(page, app);
    await expect(page.locator("#lock")).toBeEnabled();
    await expect(page.locator(OVERLAY)).toHaveCount(1);
    const { x, y } = await centreOf(page, "#lock");
    await page.touchscreen.tap(x, y);
    await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
    await page.waitForTimeout(AFTER_GESTURE_MS);
    expect(locks).toEqual([]);
    await expect(page.locator("#lock")).not.toHaveClass(/is-pending/);
  });
});

test("Escape during the reveal skips it and leaves the tour open and unseen", async ({
  page,
  app,
}) => {
  await openApp(page, app, { tourSeen: false });
  const tour = page.locator("section.tour");
  await expect(tour).toBeVisible();
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await page.waitForTimeout(AFTER_GESTURE_MS);
  await expect(tour).toBeVisible();
  expect(await page.evaluate((key) => window.localStorage.getItem(key), TOUR_STORAGE_KEY)).toBeNull();
});

test("a key skips the reveal and a bare modifier does not", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.keyboard.press("Shift");
  await page.waitForTimeout(300);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.keyboard.press("KeyA");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
});

test("a modifier combination skips without losing its default action", async ({ page, app }) => {
  // Records every keydown whose default is cancelled while Ctrl, Meta or Alt is held (N2).
  await page.addInitScript(() => {
    window.__cancelledCombos = [];
    const original = Event.prototype.preventDefault;
    Event.prototype.preventDefault = function preventDefault() {
      if (this.type === "keydown" && (this.ctrlKey || this.metaKey || this.altKey)) {
        window.__cancelledCombos.push(this.key);
      }
      return original.call(this);
    };
  });
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.keyboard.press("Control+KeyB");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  expect(await page.evaluate(() => window.__cancelledCombos)).toEqual([]);
});

test("a hidden page skips the reveal", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "hidden" });
    Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
    document.dispatchEvent(new Event("visibilitychange", { bubbles: true }));
  });
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
});

test.describe("reduced motion", () => {
  test.use({ reducedMotion: "reduce" });

  test("with reduced motion the reveal adds nothing", async ({ page, app }) => {
    // Installed before any page script: every added canvas and every inline style write.
    await page.addInitScript(() => {
      window.__revealMutations = [];
      new MutationObserver((records) => {
        for (const record of records) {
          if (record.type === "attributes") {
            window.__revealMutations.push(`style on ${record.target.nodeName}`);
          }
          for (const node of record.addedNodes) {
            if (node.nodeName === "CANVAS") {
              window.__revealMutations.push("canvas added");
            }
          }
        }
      }).observe(document, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ["style"],
      });
    });
    const locks = recordLocks(page);
    await openApp(page, app);
    await expect(page.locator("#state")).toHaveText("Unlocked");
    await page.waitForTimeout(1500);
    expect(await page.evaluate(() => window.__revealMutations)).toEqual([]);
    await expect(page.locator(OVERLAY)).toHaveCount(0);
    expect(locks).toEqual([]);
  });
});

test("without Path2D the reveal adds nothing", async ({ page, app }) => {
  await page.addInitScript(() => {
    delete window.Path2D;
  });
  await openApp(page, app);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  await expect(page.locator(OVERLAY)).toHaveCount(0);
});

test("an exception in a frame tears the overlay down at once", async ({ page, app }) => {
  // Every drawing call throws once the test raises the flag (frames only, setup is done).
  await page.addInitScript(() => {
    window.__breakCanvas = false;
    const proto = CanvasRenderingContext2D.prototype;
    for (const name of ["clearRect", "fillRect", "fill", "stroke", "drawImage", "setTransform"]) {
      const original = proto[name];
      proto[name] = function broken(...args) {
        if (window.__breakCanvas) {
          throw new Error("synthetic canvas failure");
        }
        return original.apply(this, args);
      };
    }
  });
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.evaluate(() => {
    window.__breakCanvas = true;
  });
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await expect(page.locator("#state")).toHaveText("Unlocked");
});

test("a stalled frame loop is ended by the hard cap", async ({ page, app }) => {
  // The first frames run, then requestAnimationFrame never calls back again.
  await page.addInitScript(() => {
    const real = window.requestAnimationFrame.bind(window);
    let frames = 0;
    window.requestAnimationFrame = (callback) => {
      frames += 1;
      return frames <= 3 ? real(callback) : frames;
    };
  });
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: REVEAL_END_TIMEOUT_MS });
});

test("no inline style is left on the cards after the end", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: REVEAL_END_TIMEOUT_MS });
  const blocks = await page.evaluate(blockStyles, BLOCKS);
  expect(blocks.length).toBeGreaterThan(0);
  for (const block of blocks) {
    expect(block.style, block.block).toBe("");
    expect(block.transform, block.block).toBe("none");
  }
});

test("no inline style is left on the cards after a skip", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  // Inside step 12 (6.85 s to about 8.6 s), while the blocks are tilted.
  await page.waitForTimeout(7300);
  await page.keyboard.press("KeyA");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  const blocks = await page.evaluate(blockStyles, BLOCKS);
  expect(blocks.length).toBeGreaterThan(0);
  for (const block of blocks) {
    expect(block.style, block.block).toBe("");
    expect(block.transform, block.block).toBe("none");
  }
});

test("no console error during the reveal", async ({ page, app }) => {
  const errors = recordRevealErrors(page);
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: REVEAL_END_TIMEOUT_MS });
  expect(errors).toEqual([]);
});

// Auditor tests (AI/auditor_constraints_brand_reveal_web.md, WT1–WT10): input that is not a
// press, cancelled or held gestures, page life-cycle edges, modified keys, listeners and frames
// left after the end, and the per-frame cost of the contours.

test("a click without a press skips the reveal and sends no lock", async ({ page, app }) => {
  // Assistive technologies and voice control can activate a button with a click alone.
  const locks = recordLocks(page);
  await openApp(page, app);
  await expect(page.locator("#lock")).toBeEnabled();
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.evaluate(() => document.querySelector("#lock").click());
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await page.waitForTimeout(AFTER_GESTURE_MS);
  expect(locks).toEqual([]);
  await expect(page.locator("#lock")).not.toHaveClass(/is-pending/);
});

test("a cancelled pointer ends the swallow within the gesture bound", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.evaluate(() => {
    const init = { bubbles: true, cancelable: true, pointerId: 7, pointerType: "touch", isPrimary: true };
    document.body.dispatchEvent(new PointerEvent("pointerdown", init));
    document.body.dispatchEvent(new PointerEvent("pointercancel", init));
  });
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
});

test("a press held after the skip is ended by the hard cap", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.mouse.move(2, 2);
  await page.mouse.down();
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: REVEAL_END_TIMEOUT_MS });
  await page.mouse.up();
});

test("pagehide ends the reveal", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.evaluate(() => window.dispatchEvent(new Event("pagehide")));
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
});

test("switching to reduced motion ends the reveal", async ({ page, app }) => {
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
});

test("a modified Escape skips the reveal and leaves the tour open and unseen", async ({
  page,
  app,
}) => {
  // tourKeydown of app.js closes the tour on any Escape, modifiers included: a combination keeps
  // its default action (N2) but never reaches the app.
  await openApp(page, app, { tourSeen: false });
  const tour = page.locator("section.tour");
  await expect(tour).toBeVisible();
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.keyboard.press("Control+Escape");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await page.waitForTimeout(AFTER_GESTURE_MS);
  await expect(tour).toBeVisible();
  expect(await page.evaluate((key) => window.localStorage.getItem(key), TOUR_STORAGE_KEY)).toBeNull();
});

test("Lock now works once the reveal has ended", async ({ page, app }) => {
  const locks = recordLocks(page);
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.keyboard.press("KeyA");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await page.waitForTimeout(AFTER_GESTURE_MS);
  await expect(page.locator("#lock")).toBeEnabled();
  const { x, y } = await centreOf(page, "#lock");
  await page.mouse.click(x, y);
  await expect.poll(() => locks.length).toBe(1);
});

test("an exception during setup leaves no overlay and no listener", async ({ page, app }) => {
  // The registration of the wheel listener throws: whatever setup attached before it is removed.
  await page.addInitScript(() => {
    const real = window.addEventListener;
    window.addEventListener = function addEventListener(type, listener, options) {
      if (type === "wheel") {
        throw new Error("synthetic setup failure");
      }
      return real.call(this, type, listener, options);
    };
  });
  const locks = recordLocks(page);
  await openApp(page, app);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  await page.waitForTimeout(1500);
  await expect(page.locator(OVERLAY)).toHaveCount(0);
  await expect(page.locator("#lock")).toBeEnabled();
  const { x, y } = await centreOf(page, "#lock");
  await page.mouse.click(x, y);
  await expect.poll(() => locks.length).toBe(1);
});

test("the frame loop stops after the reveal", async ({ page, app }) => {
  // Counts every 2D canvas call (prototype methods: the page clock of openApp replaces
  // requestAnimationFrame itself on some engines, so the frames are observed through their work).
  await page.addInitScript(() => {
    window.__canvasCalls = 0;
    const proto = CanvasRenderingContext2D.prototype;
    for (const name of Object.getOwnPropertyNames(proto)) {
      const descriptor = Object.getOwnPropertyDescriptor(proto, name);
      if (name === "constructor" || typeof descriptor.value !== "function") {
        continue;
      }
      const original = descriptor.value;
      proto[name] = function counted(...args) {
        window.__canvasCalls += 1;
        return original.apply(this, args);
      };
    }
  });
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => window.__canvasCalls)).toBeGreaterThan(0);
  await page.keyboard.press("KeyA");
  await expect(page.locator(OVERLAY)).toHaveCount(0, { timeout: SKIP_TIMEOUT_MS });
  await page.waitForTimeout(300);
  const settled = await page.evaluate(() => window.__canvasCalls);
  await page.waitForTimeout(700);
  expect(await page.evaluate(() => window.__canvasCalls)).toBe(settled);
});

test("the contour paths are parsed once", async ({ page, app }) => {
  // Counts every Path2D built from path data; frames reuse the parsed contours.
  await page.addInitScript(() => {
    const Native = window.Path2D;
    window.__parsedPaths = 0;
    function CountingPath2D(arg) {
      if (typeof arg === "string") {
        window.__parsedPaths += 1;
      }
      return arg === undefined ? new Native() : new Native(arg);
    }
    CountingPath2D.prototype = Native.prototype;
    window.Path2D = CountingPath2D;
  });
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await page.waitForTimeout(1000);
  const early = await page.evaluate(() => window.__parsedPaths);
  await page.waitForTimeout(2500);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  expect(await page.evaluate(() => window.__parsedPaths)).toBe(early);
});
