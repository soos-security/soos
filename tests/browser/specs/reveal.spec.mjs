// BRV8–BRV11: the start-up of the web app, "the curtain" (GitHub #709 PR 3, then #921; ADR
// "[2026-12-25] New Interface of the Phone Page"; Docs/UI_MOTION.md section 14). Every engine: the
// page is hidden at about 1 s and whole within 12 s, the real state is written underneath, a
// click, a tap or a key skips it and never reaches the app (no POST /api/lock, the tour stays open
// and unseen), a hidden page, an exception or a stalled frame loop end it, reduced motion starts
// nothing, and nothing is left on the tiles. The page clock is frozen (Date); rAF and timers keep
// running in real time.
//
// Before #921 the start-up was a canvas added over the page (`canvas.brand-reveal`); now it is an
// attribute of the page, `data-curtain`, that hides it, and nothing is added.
import { test, expect, openApp, TOUR_STORAGE_KEY } from "../fixtures.mjs";

const OVERLAY = "html[data-curtain]";
// Longer than the 12 s hard cap of scene.js (REVEAL_HARD_CAP_S), with a margin for slow runners.
const REVEAL_END_TIMEOUT_MS = 13000;
// A skip removes the overlay at once, or after the 600 ms gesture bound (N3).
const SKIP_TIMEOUT_MS = 2000;
// Past the 600 ms gesture bound: a late synthetic click would have reached the app by then.
const AFTER_GESTURE_MS = 900;
// Everything that the curtain moves or fades.
const BLOCKS = ".brand, .panel.is-open > .card, .panel.is-open > .card > *, .tabs";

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

// Console errors raised by scene.js or by a blocked inline style (CSP).
function recordRevealErrors(page) {
  const errors = [];
  page.on("console", (message) => {
    if (message.type() !== "error") {
      return;
    }
    const where = message.location().url || "";
    const text = message.text();
    if (where.endsWith("/scene.js") || text.includes("Content Security Policy")) {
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

// Inline style and computed transform of everything that the curtain moves.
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
  const hidden = await page.evaluate(() =>
    ["main.page", "nav.tabs"].map((selector) => {
      const style = getComputedStyle(document.querySelector(selector));
      return [style.opacity, style.pointerEvents];
    }),
  );
  expect(hidden).toEqual([
    ["0", "none"],
    ["0", "none"],
  ]);
  const cascade = page.locator("canvas.cascade");
  await expect(cascade).toHaveCount(1);
  await expect(cascade).toHaveAttribute("aria-hidden", "true");
  expect(await cascade.getAttribute("id")).toBeNull();
  const look = await cascade.evaluate((node) => {
    const style = getComputedStyle(node);
    const rect = node.getBoundingClientRect();
    return {
      position: style.position,
      covers:
        rect.left <= 0 &&
        rect.top <= 0 &&
        rect.right >= window.innerWidth &&
        rect.bottom >= window.innerHeight,
      maxPixels: node.width * node.height,
    };
  });
  expect(look.position).toBe("fixed");
  expect(look.covers).toBe(true);
  expect(look.maxPixels).toBeLessThanOrEqual(4500000);
  await page.waitForTimeout(1000);
  await expect(overlay).toHaveCount(1);
  await expect(overlay).toHaveCount(0, { timeout: REVEAL_END_TIMEOUT_MS });
  await expect(page.locator("main.page")).toHaveCSS("opacity", "1");
  await expect(page.locator("nav.tabs")).toHaveCSS("opacity", "1");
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
  const tour = page.locator("dialog.tour");
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  // The tour waits for the end of the start-up.
  await expect(tour).toBeHidden();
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
    // Installed before any page script: every start of the curtain and every animation.
    await page.addInitScript(() => {
      window.__revealMutations = [];
      new MutationObserver((records) => {
        for (const record of records) {
          window.__revealMutations.push(`${record.attributeName} on ${record.target.nodeName}`);
        }
      }).observe(document, {
        subtree: true,
        attributes: true,
        attributeFilter: ["data-curtain"],
      });
      const animate = Element.prototype.animate;
      Element.prototype.animate = function counted(...args) {
        window.__revealMutations.push(`animation on ${this.nodeName}`);
        return animate.apply(this, args);
      };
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

test("without the animation interface the reveal adds nothing", async ({ page, app }) => {
  await page.addInitScript(() => {
    delete Element.prototype.animate;
  });
  await openApp(page, app);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  await expect(page.locator(OVERLAY)).toHaveCount(0);
});

test("an exception in a frame tears the overlay down at once", async ({ page, app }) => {
  // Every drawing call of the background throws once the test raises the flag (frames only, setup
  // is done), the last one included: the end of the curtain does not depend on it.
  await page.addInitScript(() => {
    window.__breakCanvas = false;
    const proto = CanvasRenderingContext2D.prototype;
    for (const name of ["clearRect", "fillRect", "fill", "stroke", "drawImage", "setTransform"]) {
      const original = proto[name];
      proto[name] = function broken(...args) {
        if (window.__breakCanvas && this.canvas.className === "cascade") {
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
  // While the tiles fade in (1.85 s to about 3.5 s).
  await page.waitForTimeout(2600);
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
  // Escape closes a sheet, modifiers included: a combination keeps its default action (N2) but
  // never reaches the tour, which opens after the gesture.
  await openApp(page, app, { tourSeen: false });
  const tour = page.locator("dialog.tour");
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator("#state")).toHaveText("Unlocked");
  // The tour waits for the end of the start-up.
  await expect(tour).toBeHidden();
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
  // The drawing of the PC may still open, for less than two seconds.
  await page.waitForTimeout(2500);
  const settled = await page.evaluate(() => window.__canvasCalls);
  await page.waitForTimeout(1000);
  expect(await page.evaluate(() => window.__canvasCalls)).toBe(settled);
});

test("the start-up creates nothing while it runs", async ({ page, app }) => {
  // Counts every element and every path made by a script; frames reuse what the markup holds.
  await page.addInitScript(() => {
    window.__made = 0;
    const create = Document.prototype.createElement;
    Document.prototype.createElement = function counted(...args) {
      window.__made += 1;
      return create.apply(this, args);
    };
    const Native = window.Path2D;
    window.Path2D = function CountingPath2D(...args) {
      window.__made += 1;
      return new Native(...args);
    };
  });
  await openApp(page, app);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  await expect(page.locator(".battery")).toBeVisible();
  await page.waitForTimeout(700);
  const early = await page.evaluate(() => window.__made);
  await page.waitForTimeout(1200);
  await expect(page.locator(OVERLAY)).toHaveCount(1);
  expect(await page.evaluate(() => window.__made)).toBe(early);
});
