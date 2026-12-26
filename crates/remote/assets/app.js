/* soos remote companion page (GitHub #339, #921; spec AI/architect_spec_phone_interface.md,
 * behaviour Docs/REMOTE_COMPANION.md).
 *
 * This file holds the state and the requests; scene.js draws and moves, and is told only what to
 * apply. Rules of the page:
 * - Server data only ever reaches the DOM through textContent. Messages are fixed strings of
 *   this file; a browser's own error text is never shown.
 * - Nothing is optimistic, and no old state is shown as current.
 * - A protected action asks in a sheet, then for a fresh passkey check; no request leaves before
 *   the button of the sheet, and "Cancel" throws the answer away.
 * - No storage but the flag of the tour, and no script-readable cookie. A position stays in the
 *   memory of the locate block.
 * - browserCapabilities() says from feature detection only (never the User-Agent) what this
 *   browser can do; every server check is the same for every browser.
 */
"use strict";

document.documentElement.classList.add("geist");

// Show "Unreachable" when no event arrived for this long (the server re-sends every 15 s).
const STALE_UI_MS = 45000;
// After this long without the new state, the page says that the PC did not confirm.
const LOCK_CONFIRM_UI_MS = 5000;
const UNLOCK_CONFIRM_UI_MS = 5000;
const TICK_MS = 1000;
// A sheet confirms nothing earlier than this after it opened, so a double tap never does.
const SHEET_GUARD_MS = 500;
const MESSAGE_MS = 2400;
// The pauses before the page tries again by itself.
const RETRY_FIRST_MS = 2000;
const RETRY_MAX_MS = 30000;

const STATUS_PATH = "/api/status";
const EVENTS_PATH = "/api/events";
const LOCK_PATH = "/api/lock";
const UNLOCK_PATH = "/api/unlock";
const AUTH_STATE_PATH = "/api/auth/state";
const LOGIN_OPTIONS_PATH = "/api/auth/login/options";
const LOGIN_PATH = "/api/auth/login/verify";
const LOGOUT_PATH = "/api/auth/logout";
const UNLOCK_OPTIONS_PATH = "/api/auth/unlock/options";
const LOST_MODE_PATH = "/api/lost-mode";
const LOST_MODE_OPTIONS_PATH = "/api/auth/lost-mode/options";
const REGISTER_OPTIONS_PATH = "/api/auth/register/options";
const REGISTER_PATH = "/api/auth/register/verify";
const ALERTS_PATH = "/api/alerts";
const ALERTS_ACK_PATH = "/api/alerts/ack";
const PUSH_PATH = "/api/push";
const PASSKEYS_PATH = "/api/passkeys";
const PUSH_SUBSCRIBE_PATH = "/api/push/subscribe";
const PUSH_UNSUBSCRIBE_PATH = "/api/push/unsubscribe";
const PUSH_TEST_PATH = "/api/push/test";
const SERVICE_WORKER_PATH = "/sw.js";
const OFFLINE_PATH = "/api/offline";
// Offline rows kept in the thread (the PC keeps at most 32).
const OFFLINE_HISTORY_SHOWN = 10;
const OFFLINE_REASONS = {
  network_lost: "Network lost",
  wifi_disabled: "Wi-Fi turned off",
  sleep: "Asleep",
  shutdown_or_crash: "Shut down or crashed",
};
// Attempts kept in the thread, of each of the two lists (the server keeps at most 32).
const ALERTS_HISTORY_SHOWN = 10;
// At this level or under, on battery, the level is shown as low.
const BATTERY_LOW_PERCENT = 20;
// Lines of the thread before "Show everything"; an attempt not looked at is always among them.
const THREAD_SHOWN = 5;

// The place of an attempt, as the start of a line and inside a sentence.
const ALERT_SOURCES = {
  lock_screen: ["On the lock screen", "on the lock screen"],
  sudo: ["With sudo", "with sudo"],
  login: ["At the login screen", "at the login screen"],
  other: ["Elsewhere on the PC", "elsewhere on the PC"],
};

const ALERT_ACCOUNTS = {
  owner: "your account",
  root: "root",
  other: "another account",
};

const ALERT_REASONS = {
  no_journal_access: "the account cannot read the system journal",
  journal_reader_failed: "journal reader stopped",
  owner_unresolved: "the owner account could not be resolved",
  overflow: "attempt counter exhausted, restart the service",
  rng_failed: "the random source failed",
};

const LABELS = {
  locked: "Locked",
  unlocked: "Unlocked",
  no_session: "No session",
  unavailable: "Unavailable",
  unreachable: "Unreachable",
  unknown: "Connecting",
};
// The line under the large state when nothing more is known.
const STATE_LINES = {
  no_session: "Nobody is signed in on the PC",
  unavailable: "The PC answers, but its session cannot be read",
  unreachable: "Off, asleep or without network",
  unknown: "Reaching your PC",
};

const OFF_HERE_TEXT = "Off on this PC. It can be turned on in soos on the PC, in Settings.";
const OFF_SHORT_TEXT = "Off on this PC";
const SILENT_TEXT = "The PC does not answer.";
const ASKED_TEXT = "Asked. Waiting for the PC…";
const UNCONFIRMED_TEXT = "The PC did not confirm";
const LOCK_UNCONFIRMED_TEXT = "The PC did not confirm. Check that it is really locked.";
const SESSION_ENDED_TEXT = "Your session ended, please sign in again";
const NEEDS_SESSION_TEXT = "Sign in to act on your PC";
const NO_PASSKEY_TEXT = "No passkey is registered yet";
const UNLOCK_OFF_TEXT = "Unlocking from a phone is turned off on this PC.";
const LOCK_OFF_TEXT = "Locking from a phone is turned off on this PC.";
const LOCK_TAILNET_TEXT = "Locking works only on your own network.";
const UNLOCK_REFUSED_TEXT = "Unlocking from a phone is turned off on this PC, or lost mode is on.";
const LOCK_SCREEN_UNSEEN_TEXT =
  "The lock screen is not monitored on this PC, so soos cannot see attempts there. See lock_screen_programs in remote.toml.";

// The six WebAuthn transport names (anything else is dropped).
const PASSKEY_TRANSPORTS = ["internal", "hybrid", "usb", "nfc", "ble", "smart-card"];
// Most credentials named on the unlock and camera ceremonies (the server stores at most 4).
const MAX_NAMED_CREDENTIALS = 4;
// Most transport names sent with a registration (the server refuses more than 8).
const MAX_REGISTER_TRANSPORTS = 8;
const PASSKEY_PROMPT_TEXT = "Confirm with your passkey (Face ID, fingerprint or screen lock)…";
// What each passkey prompt is for (GitHub #478): the line of an automatic sign-in, which has no
// sheet, then the titles of the sheet while the passkey is awaited.
const PASSKEY_PROMPTS = {
  login: "Sign in to soos. " + PASSKEY_PROMPT_TEXT,
};
const PASSKEY_TITLES = {
  login: "Sign in to soos",
  unlock: "Unlock the PC",
  cameraView: "Start the camera view",
  ring: "Ring the PC",
  locate: "Locate the PC",
  lostMode: "Turn on lost mode",
  intruderDisarm: "Disarm the alarm",
  intruderThreshold: "Change the alarm",
  enroll: "Add this device's passkey",
};
const PUSH_UNSUPPORTED_TEXT =
  "On iPhone, notifications need the home-screen app (iOS 16.4 or later); this browser does not support them";
const PUSH_BLOCKED_TEXT = "Notifications are blocked: allow them for this site in the browser or phone settings";
const PUSH_WORKER_FAILED_TEXT =
  "Notifications could not start: the service worker did not register (reload the page and try again)";
const PUSH_HOME_SCREEN_TEXT =
  "On iPhone and iPad, notifications only work in the home-screen app: tap Share, then Add to Home Screen, and open soos from the new icon (iOS 16.4 or later)";
const PUSH_NO_WORKER_TEXT =
  "Notifications need a service worker, which this window does not allow (private windows block it): open the page in a normal window";
const PUSH_NO_SERVICE_TEXT =
  "This browser has no working push service: in Brave, turn on Use Google services for push messaging; otherwise use Chrome, Firefox, Safari or Samsung Internet";
const PUSH_STALE_TEXT =
  "An older notification subscription is in the way: reload the page, then enable notifications again";
const PUSH_TIMEOUT_TEXT = "The PC did not confirm the subscription in time: check the connection and try again";
const PUSH_UNREACHABLE_TEXT =
  "The PC could not be reached to save the subscription: check the connection and try again";
const PUSH_SLOW_TEXT = "The browser's push service did not answer in time: try again";
// Fixed texts for the browser's push errors, by DOMException name.
const PUSH_ERROR_TEXTS = {
  NotAllowedError: PUSH_BLOCKED_TEXT,
  AbortError: PUSH_NO_SERVICE_TEXT,
  NotSupportedError: PUSH_NO_SERVICE_TEXT,
  InvalidStateError: PUSH_STALE_TEXT,
  SecurityError: PUSH_NO_WORKER_TEXT,
};
const PASSKEY_UNSUPPORTED_TEXT =
  "This browser cannot use passkeys, so sign-in, unlock, the camera view and every other protected action are off here";
// Fixed texts for the browser's passkey errors, by DOMException name.
const PASSKEY_ERROR_TEXTS = {
  NotAllowedError: "The passkey check was cancelled or timed out",
  SecurityError: "This address cannot use the passkey: open the exact address the passkey was made for",
  NotSupportedError: "This browser or device cannot create this kind of passkey",
};
// Longest wait for an active service worker before subscribing; also the whole budget of an
// "Enable notifications" tap from the permission answer on.
const SERVICE_WORKER_READY_TIMEOUT_MS = 10000;
// Longest wait for each sign-in request (challenge, then verification), so a stalled request
// never leaves the sign-in button disabled (GitHub #893).
const LOGIN_REQUEST_TIMEOUT_MS = 15000;
const LOGIN_TIMEOUT_TEXT = "The PC did not answer in time: check the connection and try again";
// A session refused right after an automatic sign-in never chains prompts (GitHub #893).
const AUTO_SIGN_IN_REPEAT_MS = 60000;
// Status refresh cadence when the browser has no EventSource (the server's keep-alive cadence).
const STATUS_POLL_MS = 15000;

// Results shared by every passkey ceremony.
const PASSKEY_REASONS = {
  passkey_rejected: "The passkey was not accepted, try again",
  device_bound_required:
    "This needs a device-bound passkey or security key, not a synced one (device_bound_actions in remote.toml)",
  passkey_required: "A passkey check (Face ID, fingerprint or screen lock) is required for every unlock",
  passkeys_not_configured: "Passkeys are not configured (rp_id in remote.toml)",
  no_passkey: "No passkey is registered yet",
  login_required: "Please sign in again",
  rate_limited: "Too many attempts, please wait a moment",
  too_many_challenges: "Too many pending requests, please wait a moment",
  too_many_sessions: "Too many signed-in devices, wait a minute and retry",
  store_unavailable: "The passkey store is unavailable on the PC",
  busy: "The PC is busy, try again",
  registration_conflict:
    "Enrollment changed meanwhile: get a new code and retry; remove the extra passkey from the phone's password manager",
  body_too_large: "Request too large",
  bad_request: "Request refused (malformed)",
  enroll_code_rejected: "The enrollment code is wrong or expired",
  passkey_limit: "The maximum number of passkeys is registered",
  already_registered: "This passkey is already registered",
  unavailable: "The PC is unavailable",
  forbidden: "Request refused",
  misdirected_request: "Open this page at the address that soos shows on the PC",
};
// Enrollment adds the error of a passkey that already exists (create() only).
const ENROLL_ERROR_TEXTS = Object.assign({}, PASSKEY_ERROR_TEXTS, {
  InvalidStateError: PASSKEY_REASONS.already_registered,
});

const statusCard = document.getElementById("status-card");
const statTile = statusCard.querySelector(".stat-tile");
const stateNode = document.getElementById("state");
const activityNode = document.getElementById("activity");
const updatedNode = document.getElementById("updated");
const feedbackNode = document.getElementById("feedback");
const lockButton = document.getElementById("lock");
const unlockButton = document.getElementById("unlock");
const attemptsTile = document.querySelector("section.attempts");
const attemptsTitle = attemptsTile.querySelector(".attempts-title");
const attemptsLine = attemptsTile.querySelector(".attempts-line");
const loginSection = document.getElementById("login");
const loginButton = document.getElementById("login-button");
const loginFeedback = document.getElementById("login-feedback");
const loginBack = loginSection.querySelector("button.back");
const logoutButton = document.getElementById("logout");
const enrollSection = document.getElementById("enroll");
const enrollCode = document.getElementById("enroll-code");
const enrollButton = document.getElementById("enroll-button");
const enrollFeedback = document.getElementById("enroll-feedback");
const enrollForm = enrollSection.querySelector(".enroll-form");
const enrollInternet = enrollSection.querySelector(".enroll-internet");
const enrollBack = enrollSection.querySelector("button.back");
const enrollSignIn = enrollSection.querySelector(".enroll-sign-in");
const pairingSection = enrollSection.querySelector(".pairing");
const openInAppLink = pairingSection.querySelector("a.open-in-app");
const alertsSection = document.getElementById("alerts");
const alertsHero = alertsSection.querySelector(".hero");
const alertsSummary = document.getElementById("alerts-summary");
const alertsCoverage = document.getElementById("alerts-coverage");
const alertsAckButton = document.getElementById("alerts-ack");
const alertsFeedback = document.getElementById("alerts-feedback");
const answerLockButton = alertsSection.querySelector(".answer-lock");
const answerAlarmButton = alertsSection.querySelector(".answer-alarm");
const answerButtons = alertsSection.querySelector(".pair");
const threadSection = document.querySelector("section.thread");
const threadDays = threadSection.querySelectorAll(".day");
const threadNote = threadSection.querySelector(".thread-note");
const threadAllButton = threadSection.querySelector(".thread-all");
const lineTemplate = document.querySelector(".line-template");
const pushSection = document.getElementById("push");
const pushStateNode = document.getElementById("push-state");
const pushSteps = pushSection.querySelector(".push-steps");
const pushLast = pushSection.querySelector(".push-last");
const pushList = pushSection.querySelector(".push-list");
const pushCount = pushSection.querySelector(".push-count");
const pushDevices = document.getElementById("push-devices");
const pushHint = document.getElementById("push-hint");
const pushEnableButton = document.getElementById("push-enable");
const pushTestButton = document.getElementById("push-test");
const pushDisableButton = document.getElementById("push-disable");
const pushFeedback = document.getElementById("push-feedback");
const ringSection = document.querySelector("section.ring");
const ringLine = ringSection.querySelector(".ring-line");
const ringReach = ringSection.querySelector(".reach");
const ringVolume = ringSection.querySelector(".ring-volume");
const ringVolumeValue = ringSection.querySelector(".ring-volume-value");
const ringDurations = ringSection.querySelectorAll(".ring-durations button");
const ringStateNode = ringSection.querySelector(".ring-state");
const ringOutputNode = ringSection.querySelector(".ring-output");
const ringLeftNode = ringSection.querySelector(".ring-left");
const ringStartButton = ringSection.querySelector(".ring-start");
const ringStopButton = ringSection.querySelector(".ring-stop");
const ringFeedback = ringSection.querySelector(".ring-feedback");
const intruderSection = document.querySelector("section.intruder");
const intruderStateNode = intruderSection.querySelector(".intruder-state");
const intruderReasonNode = intruderSection.querySelector(".intruder-reason");
const intruderBanner = intruderSection.querySelector(".intruder-banner");
const intruderCountNode = intruderSection.querySelector(".intruder-count");
const intruderHint = intruderSection.querySelector(".intruder-hint");
const intruderArmButton = intruderSection.querySelector(".intruder-arm");
const intruderDisarmButton = intruderSection.querySelector(".intruder-disarm");
const intruderStopButton = intruderSection.querySelector(".intruder-stop");
const intruderFeedback = intruderSection.querySelector(".intruder-feedback");
const intruderThresholdNode = intruderSection.querySelector(".intruder-threshold");
const intruderLessButton = intruderSection.querySelector(".intruder-less");
const intruderMoreButton = intruderSection.querySelector(".intruder-more");
const intruderThresholdSave = intruderSection.querySelector(".intruder-threshold-save");
const lostSection = document.querySelector("section.lost");
const lostLine = lostSection.querySelector(".lost-line");
const lostModeButton = document.getElementById("lost-mode");
const lostFeedback = lostSection.querySelector(".lost-feedback");
const passkeysSection = document.querySelector("section.passkeys");
const addPasskeyRow = passkeysSection.querySelector(".add-passkey");
const batteryNode = statusCard.querySelector(".battery");
const pageNode = document.querySelector("main.page");
const panels = document.querySelectorAll(".panel");
const tabsNode = document.querySelector("nav.tabs");
const tabButtons = tabsNode.querySelectorAll("button");
const retryButtons = document.querySelectorAll("button.retry");
const linkLine = document.querySelector(".link-line");
const messageNode = document.querySelector(".said");

let source = null;
let statusPoll = null;
let latest = null;
let lastEventAt = 0;
// True once the PC answered and as long as nothing says that it stopped.
let answering = false;
// What GET /api/auth/state said last; it decides nothing the server does not check again.
let access = {};
let retryTimer = null;
let retryWait = RETRY_FIRST_MS;
let messageTimer = null;
let lockRequestedAt = 0;
let lockConfirmTimer = null;
// The line of the function that asked for the lock: PC, Live or Activity.
let lockLine = feedbackNode;
let unlockRequestedAt = 0;
let unlockConfirmTimer = null;
let signedOut = false;
// The automatic passkey prompt (GitHub #893).
let autoSignInFirstScreen = true;
let autoSignInOnLanding = true;
let autoSignInArmed = false;
let autoSignInSuppressed = false;
let autoSignInText = " ";
let loginPending = false;
let autoSignInAt = 0;
let alertsView = null;
let offlineView = null;
let pushView = null;
let pushRegistration = null;
let batteryView = null;
let threadOpen = false;

// The drawings and the movements; without scene.js every change is immediate.
const scene = window.soosScene || {
  refresh: function () {},
  change: function (apply) {
    apply();
  },
  fold: function (_body, _opens, apply) {
    apply();
  },
  sheetIn: function () {},
  sheetOut: function (_sheet, close) {
    close();
  },
  corner: function () {},
  endCurtain: function () {},
  afterCurtain: function (next) {
    next();
  },
};

function setText(node, text) {
  // An unchanged line is not written again, so a screen reader does not repeat it.
  if (node.textContent !== text) {
    node.textContent = text;
  }
  // A line with nothing to say takes no room (style.css).
  node.classList.toggle("is-empty", text.trim() === "");
}

// Writes under a button why it is off, and erases it once that is over. An answer written there
// meanwhile stays.
const offTexts = new Map();

function offLine(node, why) {
  if (why !== null) {
    offTexts.set(node, why);
    setText(node, why);
  } else if (offTexts.has(node)) {
    if (node.textContent === offTexts.get(node)) {
      setText(node, " ");
    }
    offTexts.delete(node);
  }
}

// The one message at the bottom: a success, or "The check was cancelled". Never a refusal.
// The same words twice are still a change, so that a screen reader reads them again.
function say(text) {
  setText(messageNode, messageNode.textContent === text ? text + "\u00a0" : text);
  messageNode.classList.add("is-shown");
  clearTimeout(messageTimer);
  messageTimer = setTimeout(function () {
    messageNode.classList.remove("is-shown");
  }, MESSAGE_MS);
}

// The browser features the page relies on, from feature detection only (never the
// User-Agent). Pure: no request, no DOM write, no storage; recomputed on every call.
function browserCapabilities() {
  const nav = window.navigator;
  const store = nav.credentials;
  const display =
    typeof window.matchMedia === "function" ? window.matchMedia("(display-mode: standalone)") : null;
  return {
    webauthn:
      typeof window.PublicKeyCredential !== "undefined" &&
      !!store &&
      typeof store.get === "function" &&
      typeof store.create === "function",
    serviceWorker: "serviceWorker" in nav,
    push: "PushManager" in window,
    notifications: "Notification" in window,
    standalone: nav.standalone === true || (display !== null && display.matches === true),
    // iPhone and iPad WebKit (Safari and every other iOS browser): wording only.
    homeScreen: "standalone" in nav,
    eventSource: typeof window.EventSource !== "undefined",
    streams:
      typeof window.ReadableStream !== "undefined" &&
      typeof window.AbortController !== "undefined" &&
      typeof window.Response !== "undefined" &&
      "body" in window.Response.prototype,
    imageBitmap: typeof window.createImageBitmap === "function",
  };
}

// An error whose message is one of this file's fixed texts.
function fixedError(text) {
  const error = new Error(text);
  error.fixed = true;
  return error;
}

// The text to show for a failure: a fixed text of this file, the fixed text for the browser's
// error name, or the fallback; a browser's own message is never shown.
function failureText(error, names, fallback) {
  if (error && error.fixed === true && typeof error.message === "string") {
    return error.message;
  }
  if (error && typeof error.name === "string" && Object.prototype.hasOwnProperty.call(names, error.name)) {
    return names[error.name];
  }
  return fallback;
}

// Settles like `promise`, or fails with the fixed `text` at `deadline` (Date.now() ms); the
// timer is cleared on both outcomes.
function beforeDeadline(promise, deadline, text) {
  return new Promise(function (resolve, reject) {
    const timer = setTimeout(function () {
      reject(fixedError(text));
    }, Math.max(0, deadline - Date.now()));
    promise.then(
      function (value) {
        clearTimeout(timer);
        resolve(value);
      },
      function (error) {
        clearTimeout(timer);
        reject(error);
      }
    );
  });
}

function reasonFor(result, extra, fallback) {
  if (Object.prototype.hasOwnProperty.call(extra, result)) {
    return extra[result];
  }
  if (Object.prototype.hasOwnProperty.call(PASSKEY_REASONS, result)) {
    return PASSKEY_REASONS[result];
  }
  return fallback;
}

// --- base64url <-> ArrayBuffer (no padding), written by hand

function toBase64Url(buffer) {
  const bytes = new Uint8Array(buffer);
  let binary = "";
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64Url(text) {
  const base64 = text.replace(/-/g, "+").replace(/_/g, "/");
  const padded = base64 + "===".slice((base64.length + 3) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
}

// --- JSON requests

// { status, result, body } of an answer; a body that is not JSON counts as empty.
function readAnswer(response) {
  return response
    .json()
    .catch(function () {
      return {};
    })
    .then(function (json) {
      return { status: response.status, result: json.result, body: json };
    });
}

// One POST with a JSON body, or none. The challenge of a check belongs to the sheet that asked
// for it: stopped meanwhile, it is thrown away; refused, the sheet closes.
function postJson(path, action, body) {
  const asked = path.endsWith("/options") ? check : null;
  const headers = { "X-Soos-Action": action };
  const init = { method: "POST", cache: "no-store", headers: headers, signal: signalOf(asked) };
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  return fetch(path, init)
    .then(readAnswer)
    .then(
      function (outcome) {
        if (outcome.status !== 200) {
          endCheck(asked);
        }
        return passed(asked, outcome);
      },
      function (error) {
        endCheck(asked);
        throw passed(asked, error);
      }
    );
}

// Reads `path` for the function `ask`. What could not be read is asked again with the next news of
// the PC (`accept`, 15 s at most).
const missed = new Set();

function getJson(path, ask) {
  missed.delete(ask);
  return fetch(path, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .catch(function (error) {
      missed.add(ask);
      throw error;
    });
}

function assertionBody(credential) {
  const response = credential.response;
  const body = {
    id: toBase64Url(credential.rawId),
    client_data_json: toBase64Url(response.clientDataJSON),
    authenticator_data: toBase64Url(response.authenticatorData),
    signature: toBase64Url(response.signature),
  };
  if (response.userHandle) {
    body.user_handle = toBase64Url(response.userHandle);
  }
  return body;
}

// The known transport names of a server or browser list (anything else is dropped).
function knownTransports(list) {
  if (!Array.isArray(list)) {
    return [];
  }
  return list.filter(function (name) {
    return typeof name === "string" && PASSKEY_TRANSPORTS.indexOf(name) !== -1;
  });
}

// A modal passkey assertion over a challenge of the server. With `nameCredentials` its credentials are
// the allow list, so the phone goes straight to the fingerprint; sign-in never names one.
function getAssertion(options, nameCredentials) {
  if (!browserCapabilities().webauthn) {
    return Promise.reject(fixedError(PASSKEY_UNSUPPORTED_TEXT));
  }
  const publicKey = {
    challenge: fromBase64Url(options.challenge),
    rpId: options.rp_id,
    timeout: options.timeout_ms,
    userVerification: "required",
  };
  if (nameCredentials === true && Array.isArray(options.allow_credentials)) {
    const named = options.allow_credentials
      .filter(function (entry) {
        return entry !== null && typeof entry === "object" && typeof entry.id === "string";
      })
      .slice(0, MAX_NAMED_CREDENTIALS)
      .map(function (entry) {
        return {
          type: "public-key",
          id: fromBase64Url(entry.id),
          transports: knownTransports(entry.transports),
        };
      });
    if (named.length > 0) {
      publicKey.allowCredentials = named;
    }
  }
  const asked = check;
  scene.endCurtain();
  return answered(asked, navigator.credentials.get({ publicKey: publicKey, signal: signalOf(asked) }));
}

// --- the question before a protected action, and the wait for the passkey
// One sheet for every question. No request leaves before its button, which works only for a new
// press, SHEET_GUARD_MS after the sheet opened. While the passkey is awaited the same sheet says
// what it is for, and "Cancel", Escape, the back gesture and a tap outside stop the check.

const questionSheet = document.querySelector("dialog.ask");
const questionTitle = questionSheet.querySelector("h2");
const questionText = questionSheet.querySelector(".detail");
const questionConfirm = questionSheet.querySelector(".sheet-confirm");
const questionLabel = questionSheet.querySelector(".sheet-confirm-label");
const questionKey = questionConfirm.querySelector(".icon");
const questionCancel = questionSheet.querySelector(".sheet-cancel");
// The question on screen: { run, purpose, openedAt, pressed }, or null.
let question = null;
// The AbortController of the passkey check on screen, or null.
let check = null;
// The purposes whose passkey or request is on its way.
const running = new Set();

// `moves`: the sheet comes up, also when it was on its way out.
function openQuestionSheet(title, text, moves) {
  setText(questionTitle, title);
  setText(questionText, text);
  if (!questionSheet.open) {
    questionSheet.showModal();
  }
  if (moves) {
    scene.sheetIn(questionSheet);
  }
  questionCancel.focus();
}

// Asks `words` ({ title, text, button, danger, purpose }); `run` starts only from the button.
// Without a purpose there is no passkey (signing out).
function askFirst(words, run) {
  question = {
    run: run,
    purpose: words.purpose,
    openedAt: performance.now(),
    pressed: false,
  };
  questionSheet.classList.remove("is-waiting");
  questionConfirm.classList.toggle("danger", words.danger === true);
  questionKey.toggleAttribute("hidden", words.purpose === undefined);
  setText(questionLabel, words.button);
  openQuestionSheet(words.title, words.text, true);
}

// The same sheet while the passkey is awaited.
function waitForPasskey(purpose) {
  const moves = question === null;
  question = null;
  check = new AbortController();
  check.purpose = purpose;
  questionSheet.classList.add("is-waiting");
  openQuestionSheet(PASSKEY_TITLES[purpose], PASSKEY_PROMPT_TEXT, moves);
}

function questionReady() {
  return question !== null && performance.now() - question.openedAt >= SHEET_GUARD_MS;
}

function closeQuestionSheet() {
  question = null;
  if (questionSheet.open) {
    scene.sheetOut(questionSheet, function () {
      // A question asked meanwhile keeps the sheet.
      if (question === null && check === null) {
        questionSheet.close();
      }
    });
  }
}

// "Cancel", Escape, the back gesture or a tap outside.
function cancelQuestion() {
  if (check !== null) {
    check.abort();
    check = null;
    say("The check was cancelled");
  }
  closeQuestionSheet();
}

// The page is hidden or the PC is silent: no button waits for a press. A passkey check goes on: its
// own window can hide the page, and its answer is a new act of the person.
function closeQuestion() {
  if (check === null) {
    dropQuestion();
  }
}

// The session ended or the page is left: nothing stays asked, and nothing is said about it.
function dropQuestion() {
  if (check !== null) {
    check.abort();
    check = null;
  }
  closeQuestionSheet();
}

// The PC changed state: what was asked of it no longer holds. Signing in and linking this phone do
// not depend on its state.
function stateMoved() {
  if (question !== null || (check !== null && check.purpose !== "login" && check.purpose !== "enroll")) {
    cancelQuestion();
  }
}

// An automatic sign-in has no sheet, so it has no check and nothing stops it.
function signalOf(asked) {
  return asked === null ? undefined : asked.signal;
}

// `value`, unless the person stopped the check `asked` meanwhile. The empty text leaves no line.
function passed(asked, value) {
  if (asked !== null && asked.signal.aborted) {
    throw fixedError(" ");
  }
  return value;
}

// The check `asked` is over: its sheet closes, never the one of a later check.
function endCheck(asked) {
  if (asked !== null && check === asked) {
    check = null;
    closeQuestionSheet();
  }
}

// What the passkey answers to the check `asked`. The sheet closes before anything is sent, so
// "Cancel" can never come too late.
function answered(asked, answer) {
  return answer.then(
    function (credential) {
      endCheck(asked);
      return passed(asked, credential);
    },
    function (error) {
      endCheck(asked);
      throw passed(asked, error);
    }
  );
}

questionConfirm.addEventListener("pointerdown", function () {
  if (question !== null) {
    question.pressed = questionReady();
  }
});
questionConfirm.addEventListener("keydown", function (event) {
  if (event.repeat) {
    event.preventDefault();
  }
});
questionConfirm.addEventListener("click", function (event) {
  // `detail` is 0 for a key or a screen reader; a finger or a mouse must have pressed here.
  if (!questionReady() || (event.detail !== 0 && !question.pressed)) {
    return;
  }
  const asked = question;
  if (asked.purpose === undefined) {
    closeQuestionSheet();
  } else {
    waitForPasskey(asked.purpose);
  }
  // The button of the action stays off until the PC answered.
  running.add(asked.purpose);
  renderFunctions();
  Promise.resolve(asked.run()).finally(function () {
    running.delete(asked.purpose);
    renderFunctions();
  });
});
questionCancel.addEventListener("click", cancelQuestion);
questionSheet.addEventListener("cancel", function (event) {
  event.preventDefault();
  cancelQuestion();
});
questionSheet.addEventListener("click", function (event) {
  if (event.target === questionSheet) {
    cancelQuestion();
  }
});
// The browser may close a dialog by itself (a second back gesture).
questionSheet.addEventListener("close", function () {
  if (question !== null || check !== null) {
    dropQuestion();
  }
});

// --- screens

// The tab of the app, kept while another screen is shown.
let openTab = "pc";
let shownPanel = "pc";

// Shows one panel: a tab, "login" or "enroll". Immediate; showTab() adds the movement.
function showPanel(name) {
  const alone = name === "login" || name === "enroll";
  if (!alone) {
    openTab = name;
  }
  shownPanel = name;
  panels.forEach(function (panel) {
    panel.classList.toggle("is-open", panel.dataset.panel === name);
  });
  pageNode.classList.toggle("is-alone", alone);
  pageNode.scrollTop = 0;
  tabsNode.hidden = alone;
  tabsNode.dataset.open = openTab;
  tabButtons.forEach(function (button) {
    if (button.dataset.tab === openTab) {
      button.setAttribute("aria-current", "page");
    } else {
      button.removeAttribute("aria-current");
    }
  });
  if (name !== "live") {
    stopCameraView("Camera view stopped");
  }
}

// A tap on the bar, a row that leads elsewhere, or a notification. The open tab goes back to
// its top; the ring and the alarm are asked again when Protect opens. `arrive` runs once it is open.
function showTab(name, arrive) {
  if (name === shownPanel) {
    pageNode.scrollTo({ top: 0, behavior: "smooth" });
    return;
  }
  scene.change(function () {
    showPanel(name);
    if (arrive !== undefined) {
      arrive();
    }
  });
  if (name === "protect" && answering) {
    fetchRing();
    fetchIntruder();
  }
}

// Opens or closes a row of Protect; one is open at a time.
function toggleFold(section, opens) {
  document.querySelectorAll("section.fold").forEach(function (other) {
    const open = other === section && opens;
    if (other.classList.contains("is-open") === open) {
      return;
    }
    other.querySelector(".row").setAttribute("aria-expanded", String(open));
    scene.fold(other.querySelector(".fold-body"), open, function () {
      other.classList.toggle("is-open", open);
    });
  });
}

// Every place of the page that a guide row or a tile can lead to.
const PLACES = {
  status: ["pc", statusCard],
  logout: ["settings", logoutButton],
  alerts: ["activity", alertsSection],
  push: ["settings", pushSection],
  offline: ["activity", threadSection],
  camera: ["live", document.querySelector("section.viewer")],
  ring: ["protect", ringSection],
  intruder: ["protect", intruderSection],
};

// Shows a place and gives it the focus.
function showPlace(name) {
  const place = PLACES[name];
  const arrive = function () {
    if (place[1].classList.contains("fold")) {
      toggleFold(place[1], true);
    }
    if (!place[1].matches("button")) {
      place[1].tabIndex = -1;
    }
    place[1].focus({ preventScroll: true });
    place[1].scrollIntoView({ block: "nearest" });
  };
  if (place[0] === shownPanel) {
    arrive();
  } else {
    showTab(place[0], arrive);
  }
}

// The answers of the PC that a signed-out page must not keep.
function forgetAnswers() {
  latest = null;
  access = {};
  answering = false;
  alertsView = null;
  offlineView = null;
  pushView = null;
  ringView = null;
  intruderView = null;
  cameraNow = null;
  phonePush = null;
  threadOpen = false;
  showLocateBefore();
  clearChildren(pushDevices);
  clearChildren(passkeysSection.querySelector(".passkeys-list"));
  threadDays.forEach(function (day) {
    clearChildren(day.querySelector("ol"));
  });
  [
    feedbackNode,
    cameraFeedback,
    alertsFeedback,
    ringFeedback,
    intruderFeedback,
    lostFeedback,
    locateFeedback,
    pushFeedback,
  ].forEach(function (node) {
    setText(node, " ");
  });
  lostModeSentAt = null;
}

function showLogin(message) {
  // The sign-in screen shown again while signed out (a resume) keeps its line, and so does a
  // sign-in ceremony in flight.
  const keepLine = loginPending || (signedOut && message === undefined);
  armAutoSignIn(signedOut, message);
  signedOut = true;
  if (!loginPending) {
    dropQuestion();
  }
  // On the own network the page can be read without a session: there is a way back.
  if (access.mode !== undefined) {
    loginBack.hidden = access.mode !== "tailnet";
  }
  tourSheet.close();
  guideSheet.close();
  closeStream();
  clearBattery();
  stopRetry();
  stopCameraView(null);
  stopRingPolling();
  stopIntruderPolling();
  forgetAnswers();
  enrollBack.hidden = true;
  enrollSignIn.hidden = false;
  render({ state: "unknown" }, true);
  renderFunctions();
  showPairingMode(false);
  if (shownPanel !== "login") {
    showPanel(enrollLanding ? "enroll" : "login");
  }
  // A sign-in ceremony in flight keeps the button disabled and its prompt line.
  loginButton.disabled = loginPending || !browserCapabilities().webauthn;
  if (!keepLine) {
    setText(loginFeedback, loginButton.disabled ? PASSKEY_UNSUPPORTED_TEXT : message || " ");
  }
  runAutoSignIn();
}

function showApp(state) {
  signedOut = false;
  settleAutoSignIn();
  access = state;
  // Sign out is offered where a session is held: always over the Internet, on the tailnet once
  // one was opened (GitHub #751).
  logoutButton.hidden = !(state.mode === "funnel" || state.session === true);
  const webauthn = browserCapabilities().webauthn;
  // The way out of "Link this phone": the app here, the sign-in screen when signed out.
  enrollBack.hidden = false;
  enrollSignIn.hidden = true;
  addPasskeyRow.hidden = !(webauthn && (state.enrollment === true || state.mode === "funnel"));
  showPairingMode(state.enrollment === true);
  if (!webauthn) {
    setText(enrollFeedback, PASSKEY_UNSUPPORTED_TEXT);
  }
  if (enrollLanding) {
    showPanel("enroll");
  } else if (shownPanel === "login") {
    showPanel(openTab);
  }
  // The rights may have changed: this phone was just linked, for example.
  renderFunctions();
  offerTour();
}

// On the own network the page reads without a session. An action that needs one opens the sign-in
// screen, which comes back to the same place. Nothing is sent by itself.
function withSession(run) {
  return function (event) {
    if (access.session_required === true && access.session !== true) {
      showLogin(NEEDS_SESSION_TEXT);
      return;
    }
    run(event);
  };
}

// The refusal that a session ended, or never existed. True when it was handled.
function sessionEnded(result) {
  if (result !== "login_required") {
    return false;
  }
  showLogin(access.session === true || access.mode === "funnel" ? SESSION_ENDED_TEXT : NEEDS_SESSION_TEXT);
  return true;
}

// --- the state of the PC

// Buttons that ask for the lock, on three tabs; each has its own line.
const lockButtons = [lockButton, document.querySelector(".lock-for-view"), answerLockButton];

function actionsOffered() {
  // Without passkeys no session can be opened, so nothing that needs one is offered.
  return browserCapabilities().webauthn || access.session_required !== true || access.session === true;
}

// Why locking is off from here, or null.
function lockRefusal() {
  if (access.lock === "off") {
    return LOCK_OFF_TEXT;
  }
  if (access.lock === "tailnet_only") {
    return LOCK_TAILNET_TEXT;
  }
  return actionsOffered() ? null : PASSKEY_UNSUPPORTED_TEXT;
}

// Why unlocking is off from here, or null.
function unlockRefusal() {
  if (!browserCapabilities().webauthn) {
    return PASSKEY_UNSUPPORTED_TEXT;
  }
  if (access.passkeys === false) {
    return NO_PASSKEY_TEXT;
  }
  return access.unlock_enabled === false ? UNLOCK_OFF_TEXT : null;
}

// Why a function that asks for a passkey is off now, or null.
function passkeyRefusal() {
  if (!answering) {
    return SILENT_TEXT;
  }
  if (!browserCapabilities().webauthn) {
    return PASSKEY_UNSUPPORTED_TEXT;
  }
  return access.passkeys === false ? NO_PASSKEY_TEXT : null;
}

// The reason under a button; while the page is still connecting there is nothing to say.
function offReason(node, why) {
  offLine(node, latest === null ? null : why);
}

// Why the button of the state is off, or null.
function mainRefusal() {
  if (!answering) {
    return null;
  }
  return latest.state === "locked" ? unlockRefusal() : latest.state === "unlocked" ? lockRefusal() : null;
}

function render(view, reachable) {
  const state = reachable ? view.state : "unreachable";
  const known = Object.prototype.hasOwnProperty.call(LABELS, state) ? state : "unknown";
  setText(stateNode, LABELS[known]);
  stateNode.dataset.state = state;
  stateNode.className = "state state-" + state.replace(/[^a-z_]/g, "");
  statTile.dataset.state = known;
  linkLine.dataset.state = signedOut ? "off" : !reachable ? "lost" : answering ? "on" : "wait";

  if (reachable && (view.state === "locked" || view.state === "unlocked")) {
    let activity = view.active ? "Active session" : "Inactive session";
    if (view.idle) {
      activity += ", idle";
      if (typeof view.idle_since_unix_s === "number") {
        const minutes = Math.max(0, Math.floor((Date.now() / 1000 - view.idle_since_unix_s) / 60));
        activity += " for " + minutes + " min";
      }
    }
    setText(activityNode, activity);
  } else {
    setText(activityNode, STATE_LINES[known]);
  }

  lockButton.hidden = known !== "unlocked";
  unlockButton.hidden = known !== "locked";
  retryButtons.forEach(function (button) {
    button.hidden = known === "locked" || known === "unlocked";
  });
  lockButton.disabled = !(reachable && view.state === "unlocked") || lockRequestedAt !== 0 || lockRefusal() !== null;
  lockButtons.forEach(function (button) {
    button.disabled = lockButton.disabled;
  });
  unlockButton.disabled = !(reachable && view.state === "locked") || running.has("unlock") || unlockRequestedAt !== 0 || unlockRefusal() !== null;
  showBattery(reachable);
  if (reachable && view.state === "locked" && lockRequestedAt !== 0) {
    confirmLock();
  }
  if (reachable && view.state === "unlocked" && unlockRequestedAt !== 0) {
    confirmUnlock();
  }
}

// Everything that depends on what the PC says; run when that changes, never every second.
function renderFunctions() {
  renderAttempts();
  renderCamera(cameraNow);
  renderRing(ringView);
  renderLocate();
  renderIntruder(intruderView);
  renderLostMode();
  renderPush(pushView);
  scene.refresh();
}

// --- battery level

// A whole number of percent, or null.
function batteryLevel(view) {
  const p = view.percent;
  return Number.isInteger(p) && p >= 0 && p <= 100 ? p : null;
}

// The word beside the level, or null to show nothing (unknown states fail closed).
function batteryText(view) {
  if (view === null || typeof view !== "object" || typeof view.state !== "string") {
    return null;
  }
  if (view.state === "unavailable") {
    return "Battery unknown";
  }
  if (view.state !== "present") {
    return null;
  }
  const level = batteryLevel(view);
  if (level === null) {
    return "Battery unknown";
  }
  if (view.charge === "charging") {
    return "Charging";
  }
  if (view.charge === "full") {
    return "Full";
  }
  if (view.charge === "not_charging") {
    return "Plugged in, not charging";
  }
  if (view.external_power === true) {
    return "Plugged in";
  }
  if (view.charge !== "discharging") {
    return " ";
  }
  return level <= BATTERY_LOW_PERCENT ? "Low, on battery" : "On battery";
}

function showBattery(reachable) {
  const text = reachable && !signedOut ? batteryText(batteryView) : null;
  const level = text === null ? null : batteryLevel(batteryView);
  batteryNode.hidden = text === null;
  batteryNode.classList.toggle("is-unknown", level === null);
  batteryNode.classList.toggle("is-low", text === "Low, on battery");
  batteryNode.classList.toggle("is-charging", text === "Charging");
  setText(batteryNode.querySelector(".battery-word"), text === null ? " " : text);
  setText(batteryNode.querySelector(".battery-percent"), level === null ? " " : String(level));
  batteryNode.querySelector(".battery-cell").dataset.level = String(level === null ? 0 : level);
}

function renderBattery(view) {
  batteryView = view;
  showBattery(answering);
  scene.refresh();
}

function clearBattery() {
  batteryView = null;
  showBattery(false);
}

// "Updated 3 s ago", once a second. After STALE_UI_MS without news no old state is shown as current.
function renderUpdated() {
  renderCameraLeft();
  if (signedOut || latest === null || lastEventAt === 0) {
    setText(updatedNode, " ");
    return;
  }
  if (answering && Date.now() - lastEventAt > STALE_UI_MS) {
    loseThePc();
  }
  render(latest, answering);
  if (!answering) {
    setText(updatedNode, "Last answer " + whenText(lastEventAt));
    return;
  }
  followCamera();
  const seconds = Math.max(0, Math.round((Date.now() - lastEventAt) / 1000));
  setText(updatedNode, mainRefusal() || "Updated " + seconds + " s ago");
}

// The PC answered.
function accept(view) {
  const back = !answering && latest !== null;
  const moved = latest !== null && latest.state !== view.state;
  const changed = !answering || moved;
  if (back) {
    alertsView = null;
    missed.add(fetchAlerts);
  }
  latest = view;
  lastEventAt = Date.now();
  answering = true;
  render(view, true);
  renderUpdated();
  if (moved) {
    stateMoved();
    [lockLine, feedbackNode].forEach(function (line) {
      if (line.textContent.startsWith(UNCONFIRMED_TEXT)) {
        setText(line, " ");
      }
    });
  }
  if (changed) {
    if (view.state === "unlocked") {
      lostModeSentAt = null;
    }
    renderFunctions();
  }
  // A try that is on its way asks everything by itself.
  if (!back || retryTimer !== null) {
    missed.forEach(function (ask) {
      ask();
    });
  }
}

// The PC does not answer: nothing old stays on screen as if it were current, and the page
// tries again.
function loseThePc() {
  const changed = answering || latest === null;
  answering = false;
  if (changed) {
    clearBattery();
    closeQuestion();
    ringView = null;
    intruderView = null;
    cameraNow = null;
    missed.add(fetchRing).add(fetchIntruder).add(fetchCamera);
    stopRingPolling();
    stopIntruderPolling();
    render(latest === null ? { state: "unreachable" } : latest, false);
    renderFunctions();
  }
  if (retryTimer === null && !signedOut && document.visibilityState === "visible") {
    retryTimer = setTimeout(resume, retryWait);
    retryWait = Math.min(2 * retryWait, RETRY_MAX_MS);
  }
}

function stopRetry() {
  clearTimeout(retryTimer);
  retryTimer = null;
}

// The waiting mark (Docs/UI_MOTION.md W2) follows the two request flags and nothing else: it lasts at
// most LOCK_CONFIRM_UI_MS / UNLOCK_CONFIRM_UI_MS.
function syncPending() {
  lockButtons.forEach(function (button) {
    button.classList.toggle("is-pending", lockRequestedAt !== 0);
  });
  unlockButton.classList.toggle("is-pending", unlockRequestedAt !== 0);
}

function confirmLock() {
  lockRequestedAt = 0;
  syncPending();
  if (lockConfirmTimer !== null) {
    clearTimeout(lockConfirmTimer);
    lockConfirmTimer = null;
  }
  setText(lockLine, " ");
  say("The PC is locked");
}

function confirmUnlock() {
  unlockRequestedAt = 0;
  syncPending();
  if (unlockConfirmTimer !== null) {
    clearTimeout(unlockConfirmTimer);
    unlockConfirmTimer = null;
  }
  setText(feedbackNode, " ");
  say("The PC is unlocked");
}

function openStream() {
  closeStream();
  // Hidden while the PC answered: the stream opens when the page is shown.
  if (document.visibilityState !== "visible") {
    return;
  }
  if (!browserCapabilities().eventSource) {
    // No EventSource: the status is fetched at the server's keep-alive cadence instead.
    statusPoll = setInterval(function () {
      fetchStatus(true);
    }, STATUS_POLL_MS);
    return;
  }
  source = new EventSource(EVENTS_PATH);
  source.addEventListener("status", function (event) {
    try {
      accept(JSON.parse(event.data));
    } catch (_error) {
      // A malformed event is ignored; the next one or the fetch below recovers.
    }
  });
  source.addEventListener("alerts", function (event) {
    try {
      renderAlerts(JSON.parse(event.data));
    } catch (_error) {
      // A malformed event is ignored; the next one or the fetch below recovers.
    }
  });
  source.addEventListener("battery", function (event) {
    try {
      renderBattery(JSON.parse(event.data));
    } catch (_error) {
      // A malformed event is ignored; the next battery frame recovers.
    }
  });
  source.onerror = function () {
    // EventSource reconnects on its own; one fetch tells a blip, an expired session and a PC that is
    // gone apart.
    clearBattery();
    fetchStatus(true);
    // A refused stream is closed for good: the status is then polled until the next resume.
    if (source !== null && source.readyState === EventSource.CLOSED && statusPoll === null) {
      statusPoll = setInterval(function () {
        fetchStatus(true);
      }, STATUS_POLL_MS);
    }
  };
}

function closeStream() {
  if (source !== null) {
    source.close();
    source = null;
  }
  if (statusPoll !== null) {
    clearInterval(statusPoll);
    statusPoll = null;
  }
  clearBattery();
}

function fetchStatus(markUnreachableOnFailure) {
  const before = latest;
  fetch(STATUS_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (response.status === 403) {
        return response.json().then(function (body) {
          if (sessionEnded(body.result)) {
            return null;
          }
          throw new Error("status 403");
        });
      }
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(function (view) {
      if (view !== null && !signedOut) {
        retryWait = RETRY_FIRST_MS;
        // The stream said something newer meanwhile.
        if (source === null || latest === before) {
          accept(view);
        }
        fetchAlerts();
        fetchOffline();
      }
    })
    .catch(function () {
      if (markUnreachableOnFailure && !signedOut) {
        loseThePc();
      }
    });
}

// --- words shared by the lists

function plural(count, word) {
  return count + " " + word + (count === 1 ? "" : "s");
}

function clockTime(unixMs) {
  if (typeof unixMs !== "number") {
    return "--:--";
  }
  return new Date(unixMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

// Whole local days between `unixMs` and today: 0 today, 1 yesterday.
function daysAgo(unixMs) {
  const today = new Date().setHours(0, 0, 0, 0);
  return Math.round((today - new Date(unixMs).setHours(0, 0, 0, 0)) / 86400000);
}

function dayText(unixMs) {
  return new Date(unixMs).toLocaleDateString([], { month: "short", day: "numeric" });
}

// "at 19:12", "yesterday at 19:12", "Dec 12 at 19:12".
function whenText(unixMs) {
  if (typeof unixMs !== "number") {
    return "at --:--";
  }
  const days = daysAgo(unixMs);
  const day = days === 0 ? "" : days === 1 ? "yesterday " : dayText(unixMs) + " ";
  return day + "at " + clockTime(unixMs);
}

// The same, with the day always there.
function datedText(unixMs) {
  return (daysAgo(unixMs) === 0 ? "today " : "") + whenText(unixMs);
}

function durationText(ms) {
  if (typeof ms !== "number" || ms < 60000) {
    return "less than a minute";
  }
  const minutes = Math.floor(ms / 60000);
  if (minutes < 60) {
    return minutes + " min";
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 48) {
    return minutes % 60 === 0 ? hours + " h" : hours + " h " + (minutes % 60) + " min";
  }
  return Math.floor(hours / 24) + " days";
}

function clearChildren(node) {
  while (node.firstChild) {
    node.removeChild(node.firstChild);
  }
}

function labelOf(table, key, other) {
  return Object.prototype.hasOwnProperty.call(table, key) ? table[key] : other;
}

// --- failed-password alerts

function countOf(view, key) {
  return view !== null && typeof view[key] === "number" ? view[key] : 0;
}

// Attempts nobody looked at yet: the number of the bar, of the tile of PC and of the answer.
function attemptsToSee() {
  return countOf(alertsView, "unacknowledged_wrong_password") + countOf(alertsView, "unacknowledged_locked_out");
}

function lastAttemptText() {
  return whenText(alertsView.last_unix_ms) + ", " + labelOf(ALERT_SOURCES, alertsView.last_source, ALERT_SOURCES.other)[1];
}

// What the PC cannot see, as [title, text], or null when it watches everything: "All quiet" and
// "Nothing to report" are written only then.
function unseenText() {
  if (alertsView === null) {
    return ["Wrong passwords are not known yet", STATE_LINES.unknown];
  }
  if (alertsView.state === "disabled") {
    return ["Wrong passwords are not recorded on this PC", OFF_HERE_TEXT];
  }
  if (alertsView.state === "starting") {
    return ["The PC is still reading its journal", "The attempts come when it is done"];
  }
  if (alertsView.state !== "active") {
    const reason = labelOf(ALERT_REASONS, alertsView.reason, "the PC gave no reason");
    return ["Wrong passwords cannot be read", reason.charAt(0).toUpperCase() + reason.slice(1)];
  }
  return alertsView.lock_screen === "not_configured" ? ["The lock screen is not monitored", LOCK_SCREEN_UNSEEN_TEXT] : null;
}

function renderAlerts(view) {
  if (signedOut || view === null || typeof view !== "object") {
    return;
  }
  // The alarm counts the same passwords: its state may have changed too.
  if (
    alertsView !== null &&
    view.state === "active" &&
    answering &&
    JSON.stringify(view) !== JSON.stringify(alertsView)
  ) {
    fetchIntruder();
  }
  alertsView = view;
  renderAttempts();
  scene.refresh();
}

// The number on a tab, with its words for a screen reader.
function markTab(name, count) {
  const mark = tabsNode.querySelector("[data-tab=" + name + "] .mark");
  mark.hidden = count === 0;
  setText(mark.querySelector(".mark-count"), String(Math.min(count, 99)));
}

// The tile of PC, the mark of the tab, the answer and the thread.
function renderAttempts() {
  const count = attemptsToSee();
  const unseen = unseenText();
  markTab("activity", count);
  attemptsTile.hidden = signedOut || !answering || alertsView === null;
  attemptsTile.classList.toggle("is-alert", count > 0);
  if (count > 0) {
    setText(attemptsTitle, plural(count, "failed password"));
    setText(attemptsLine, "Last " + lastAttemptText());
  } else {
    setText(attemptsTitle, unseen === null ? "All quiet" : unseen[0]);
    setText(attemptsLine, unseen === null ? "No failed password to look at" : unseen[1]);
  }
  renderAnswer(count, unseen);
  renderThread();
}

function attemptsText() {
  const wrong = countOf(alertsView, "unacknowledged_wrong_password");
  const lockedOut = countOf(alertsView, "unacknowledged_locked_out");
  const refused = plural(lockedOut, "attempt") + " while locked out";
  if (lockedOut === 0) {
    return plural(wrong, "wrong password");
  }
  return wrong === 0 ? refused : plural(wrong, "wrong password") + ", " + refused;
}

// The top of Activity: attempts first, then the state of the PC. An old state is never written
// as the present one.
function renderAnswer(count, unseen) {
  const state = answering ? latest.state : "unreachable";
  const now = { locked: "The PC is locked now.", unlocked: "The PC is unlocked now." }[state] || "";
  let title;
  let text;
  if (count > 0) {
    title = attemptsText();
    text = "The last one " + lastAttemptText() + ".";
  } else if (!answering) {
    title = latest === null ? LABELS.unknown : SILENT_TEXT;
    text = latest === null ? STATE_LINES.unknown : "";
  } else if (unseen !== null) {
    title = unseen[0];
    text = unseen[1].replace(/[^.]$/, "$&.");
  } else {
    title = state === "no_session" ? STATE_LINES.no_session : "Nothing to report";
    text = "No failed password to look at.";
  }
  if (!answering && latest !== null) {
    text += " Last answer " + whenText(lastEventAt) + ".";
  }
  setText(alertsSummary, title);
  setText(alertsCoverage, [text, now].join(" ").trim());
  if (count > 0 && unseen !== null) {
    setText(alertsCoverage, alertsCoverage.textContent + " " + unseen[1]);
  }
  alertsSection.classList.toggle("is-alert", count > 0);
  alertsHero.dataset.state = state;
  alertsHero.dataset.attempts = String(count);
  const armed = intruderView !== null && intruderView.armed === true;
  alertsAckButton.hidden = !(answering && count > 0 && typeof alertsView.epoch === "string");
  answerLockButton.hidden = !(state === "unlocked" && lockRefusal() === null);
  answerAlarmButton.hidden = !(
    count > 0 &&
    state === "locked" &&
    intruderView !== null &&
    intruderView.enabled === true
  );
  setText(answerAlarmButton, armed ? "See the alarm" : "Arm the alarm");
  answerButtons.hidden = alertsAckButton.hidden && answerLockButton.hidden && answerAlarmButton.hidden;
}

// --- the thread of the day

// One entry per attempt and per offline period: { at, title, detail, count, minutes }.
function attemptLines(records, seen) {
  return (Array.isArray(records) ? records.slice(0, ALERTS_HISTORY_SHOWN) : []).map(function (record) {
    const count = typeof record.count === "number" ? record.count : 0;
    const place = labelOf(ALERT_SOURCES, record.source, ALERT_SOURCES.other)[0];
    const account = labelOf(ALERT_ACCOUNTS, record.account, ALERT_ACCOUNTS.other);
    return {
      at: record.last_unix_ms,
      title:
        record.kind === "locked_out" ? plural(count, "attempt") + " while locked out" : plural(count, "wrong password"),
      detail: place + ", " + account + (seen ? ". Seen" : ""),
      count: count,
      waits: !seen,
    };
  });
}

function offlineLines() {
  const rows = offlineView !== null && Array.isArray(offlineView.intervals) ? offlineView.intervals : [];
  return rows.slice(0, OFFLINE_HISTORY_SHOWN).map(function (row) {
    return {
      at: row.start_unix_ms,
      title: labelOf(OFFLINE_REASONS, row.reason, "Offline"),
      detail: "Until " + clockTime(row.end_unix_ms) + ", " + durationText(row.duration_ms),
      minutes: typeof row.duration_ms === "number" ? Math.floor(row.duration_ms / 60000) : 0,
      waits: false,
    };
  });
}

// What the thread cannot show.
function offlineNote() {
  if (offlineView === null) {
    return "";
  }
  if (offlineView.state === "disabled") {
    return "The times this PC was offline are not recorded on this PC.";
  }
  if (offlineView.state !== "active") {
    return offlineView.reason === "store_failed"
      ? "Offline alerts unavailable: the history file on the PC was refused"
      : "Offline alerts unavailable";
  }
  return offlineView.network_monitor === "unavailable"
    ? "Network changes are not monitored on this PC (NetworkManager not found); sleep and shutdown are"
    : "";
}

function threadLine(entry, days) {
  const line = lineTemplate.content.cloneNode(true).firstElementChild;
  const attempt = entry.count !== undefined;
  line.dataset.kind = attempt ? "attempt" : "off";
  setText(line.querySelector("time"), clockTime(entry.at));
  setText(line.querySelector("b"), entry.title);
  setText(line.querySelector(".detail"), (days > 1 ? dayText(entry.at) + ". " : "") + entry.detail);
  if (attempt) {
    const number = document.createElement("span");
    number.className = "line-count";
    setText(number, String(entry.count));
    line.querySelector(".line-mark").appendChild(number);
  } else {
    line.dataset.minutes = String(entry.minutes);
  }
  return line;
}

// The latest lines first, an attempt not looked at always among them; "Show everything" opens the
// rest. The time that nobody recorded is said by nothing here.
function renderThread() {
  const lines = attemptLines(alertsView === null ? [] : alertsView.history, false)
    .concat(attemptLines(alertsView === null ? [] : alertsView.acknowledged, true))
    .concat(offlineLines())
    .filter(function (entry) {
      return typeof entry.at === "number";
    })
    .sort(function (a, b) {
      return b.at - a.at;
    });
  const shown = lines.filter(function (entry, index) {
    return threadOpen || index < THREAD_SHOWN || entry.waits;
  });
  threadDays.forEach(function (day, index) {
    const list = day.querySelector("ol");
    clearChildren(list);
    shown.forEach(function (entry) {
      const days = Math.max(0, daysAgo(entry.at));
      if (Math.min(days, 2) === index) {
        list.appendChild(threadLine(entry, days));
      }
    });
    day.hidden = list.firstChild === null;
  });
  const empty = lines.length === 0 && alertsView !== null && offlineView !== null ? "Nothing was recorded lately." : "";
  setText(threadNote, [empty, offlineNote()].join(" ").trim());
  threadNote.hidden = threadNote.textContent === "";
  threadAllButton.hidden = !threadOpen && shown.length === lines.length;
  threadAllButton.setAttribute("aria-expanded", String(threadOpen));
  setText(threadAllButton, threadOpen ? "Show less" : "Show everything");
}

function fetchAlerts() {
  if (signedOut) {
    return;
  }
  getJson(ALERTS_PATH, fetchAlerts)
    .then(renderAlerts)
    .catch(function () {
      // The status line already reports an unreachable PC.
    });
}

// --- offline history

function renderOffline(view) {
  if (signedOut || view === null || typeof view !== "object") {
    return;
  }
  offlineView = view;
  renderThread();
  renderPush(pushView);
  scene.refresh();
}

function fetchOffline() {
  if (signedOut) {
    return;
  }
  getJson(OFFLINE_PATH, fetchOffline)
    .then(renderOffline)
    .catch(function () {
      // The status line already reports an unreachable PC or an ended session.
    });
}

function requestAlertsAck() {
  const view = alertsView;
  if (view === null || typeof view.epoch !== "string" || typeof view.through !== "number") {
    return;
  }
  alertsAckButton.disabled = true;
  setText(alertsFeedback, " ");
  fetch(ALERTS_ACK_PATH, {
    method: "POST",
    cache: "no-store",
    headers: {
      "X-Soos-Action": "alerts-ack",
      "X-Soos-Alerts-Epoch": view.epoch,
      "X-Soos-Alerts-Through": String(view.through),
    },
  })
    .then(readAnswer)
    .then(function (outcome) {
      if (outcome.status === 200) {
        renderAlerts(outcome.body);
        return;
      }
      if (sessionEnded(outcome.body.result)) {
        return;
      }
      if (outcome.body.result === "stale_view") {
        // The PC restarted since this view: show the fresh one, never acknowledge it blindly.
        setText(alertsFeedback, "New attempts since then. Look at them first.");
        fetchAlerts();
        return;
      }
      const reasons = {
        rate_limited: "Please wait a moment before acknowledging again",
        alerts_disabled: "Password alerts are disabled (password_alerts in remote.toml)",
        unavailable: "Password alerts are unavailable",
        bad_request: "The view changed, refresh and acknowledge again",
        forbidden: "Request refused",
      };
      setText(alertsFeedback, reasonFor(outcome.body.result, reasons, "Acknowledge refused (" + outcome.status + ")"));
      fetchAlerts();
    })
    .catch(function () {
      setText(alertsFeedback, "Acknowledge request failed");
    })
    .finally(function () {
      alertsAckButton.disabled = false;
    });
}

// --- lock

function lockEnded() {
  lockRequestedAt = 0;
  syncPending();
  if (lockConfirmTimer !== null) {
    clearTimeout(lockConfirmTimer);
    lockConfirmTimer = null;
  }
}

function requestLock() {
  lockButtons.forEach(function (button) {
    button.disabled = true;
  });
  setText(lockLine, ASKED_TEXT);
  lockRequestedAt = Date.now();
  syncPending();
  if (lockConfirmTimer !== null) {
    clearTimeout(lockConfirmTimer);
  }
  lockConfirmTimer = setTimeout(function () {
    lockConfirmTimer = null;
    if (lockRequestedAt !== 0) {
      lockRequestedAt = 0;
      syncPending();
      setText(lockLine, LOCK_UNCONFIRMED_TEXT);
      if (latest !== null) {
        render(latest, answering);
        renderFunctions();
      }
    }
  }, LOCK_CONFIRM_UI_MS);

  fetch(LOCK_PATH, { method: "POST", headers: { "X-Soos-Action": "lock" } })
    .then(readAnswer)
    .then(function (outcome) {
      if (outcome.status === 202) {
        return;
      }
      lockEnded();
      setText(lockLine, " ");
      if (sessionEnded(outcome.result)) {
        return;
      }
      const reasons = {
        no_session: "No session to lock",
        already_locked: "Already locked (as reported by the desktop)",
        lock_disabled: LOCK_OFF_TEXT,
        lock_tailnet_only: LOCK_TAILNET_TEXT,
        rate_limited: "Please wait a moment before locking again",
        unavailable: "logind is unavailable",
        forbidden: "Request refused",
      };
      setText(lockLine, reasonFor(outcome.result, reasons, "Lock refused (" + outcome.status + ")"));
      fetchStatus(false);
    })
    .catch(function () {
      lockEnded();
      setText(lockLine, "Lock request failed");
      fetchStatus(true);
    });
}

// The lock asked from `line`: PC, Live or Activity each show the answer under their own button.
function lockFrom(line) {
  return withSession(function () {
    lockLine = line;
    requestLock();
  });
}

// --- unlock (a fresh passkey assertion every time)

function unlockFailed(status, result) {
  unlockRequestedAt = 0;
  syncPending();
  if (unlockConfirmTimer !== null) {
    clearTimeout(unlockConfirmTimer);
    unlockConfirmTimer = null;
  }
  if (sessionEnded(result)) {
    return;
  }
  const reasons = {
    no_session: "No session to unlock",
    already_unlocked: "Already unlocked",
    rate_limited: "Please wait a moment before unlocking again",
    unavailable: "logind is unavailable",
    unlock_disabled: UNLOCK_REFUSED_TEXT,
    key_required: "Remote unlock is disabled while a security key is required on the PC",
    forbidden: "Request refused",
  };
  setText(feedbackNode, reasonFor(result, reasons, "Unlock refused (" + status + ")"));
  fetchStatus(false);
}

function requestUnlock() {
  if (!browserCapabilities().webauthn) {
    setText(feedbackNode, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(feedbackNode, " ");
  askFirst(
    {
      title: "Unlock the PC?",
      text: "Its screen opens for anyone sitting in front of it.",
      button: "Unlock with my passkey",
      purpose: "unlock",
    },
    function () {
      unlockButton.disabled = true;
      return postJson(UNLOCK_OPTIONS_PATH, "unlock-options")
        .then(function (options) {
          if (options.status !== 200) {
            unlockFailed(options.status, options.result);
            return null;
          }
          return getAssertion(options.body, true).then(function (credential) {
            setText(feedbackNode, ASKED_TEXT);
            unlockRequestedAt = Date.now();
            syncPending();
            if (unlockConfirmTimer !== null) {
              clearTimeout(unlockConfirmTimer);
            }
            unlockConfirmTimer = setTimeout(function () {
              unlockConfirmTimer = null;
              if (unlockRequestedAt !== 0) {
                running.delete("unlock");
                unlockRequestedAt = 0;
                syncPending();
                setText(feedbackNode, "The PC did not confirm the unlock.");
                if (latest !== null) {
                  render(latest, answering);
                }
              }
            }, UNLOCK_CONFIRM_UI_MS);
            return fetch(UNLOCK_PATH, {
              method: "POST",
              headers: { "X-Soos-Action": "unlock", "Content-Type": "application/json" },
              body: JSON.stringify(assertionBody(credential)),
            })
              .then(readAnswer)
              .then(function (outcome) {
                // `unlock_unconfirmed` was sent to logind and not confirmed in time: the line
                // keeps waiting for the stream.
                if (outcome.status !== 202) {
                  unlockFailed(outcome.status, outcome.result);
                }
              });
          });
        })
        .catch(function (error) {
          unlockFailed(0, "cancelled");
          setText(feedbackNode, failureText(error, PASSKEY_ERROR_TEXTS, "Unlock cancelled or failed"));
        });
    }
  );
}

// --- lost mode (a fresh passkey assertion every time; arms only, never clears)

// When this page turned it on, or null: nothing else tells the page about it.
let lostModeSentAt = null;

function renderLostMode() {
  // Lost mode only ever adds a restriction, so it is offered in every state.
  lostModeButton.disabled = passkeyRefusal() !== null || running.has("lostMode");
  const sent = lostModeSentAt !== null;
  lostSection.querySelector(".lost-before").hidden = sent;
  lostSection.querySelector(".lost-after").hidden = !sent;
  lostSection.querySelector(".lost-locked").hidden = !(answering && latest.state === "locked");
  lostLine.classList.toggle("is-hot", sent);
  setText(lostLine, sent ? "On, sent " + whenText(lostModeSentAt) : "Only the password opens the PC");
  offReason(lostFeedback, sent ? null : passkeyRefusal());
}

function lostModeFailed(status, result) {
  if (sessionEnded(result)) {
    return;
  }
  const reasons = {
    unavailable: "The PC could not arm lost mode (is soos-daemon running?)",
    rate_limited: "Too many attempts: please wait a moment",
    forbidden: "Request refused",
  };
  setText(lostFeedback, reasonFor(result, reasons, "Lost mode refused (" + status + ")"));
}

function requestLostMode() {
  if (!browserCapabilities().webauthn) {
    setText(lostFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(lostFeedback, " ");
  // A deliberate second press, then the passkey check. The PC can only be taken out of lost
  // mode on the PC itself, by an administrator.
  askFirst(
    {
      title: "Turn on lost mode?",
      text: "The PC locks at once. Only the password opens it, until an administrator ends lost mode on the PC.",
      button: "Turn on with my passkey",
      danger: true,
      purpose: "lostMode",
    },
    function () {
      return postJson(LOST_MODE_OPTIONS_PATH, "lost-mode-options")
        .then(function (options) {
          if (options.status !== 200) {
            lostModeFailed(options.status, options.result);
            return null;
          }
          return getAssertion(options.body, true).then(function (credential) {
            return postJson(LOST_MODE_PATH, "lost-mode", assertionBody(credential)).then(function (outcome) {
              if (outcome.status === 202) {
                lostModeSentAt = Date.now();
                renderLostMode();
              } else {
                lostModeFailed(outcome.status, outcome.result);
              }
            });
          });
        })
        .catch(function (error) {
          setText(lostFeedback, failureText(error, PASSKEY_ERROR_TEXTS, "Lost mode cancelled or failed"));
        });
    }
  );
}

// --- locate this PC (GitHub #679; a fresh passkey assertion every time)
// The position is never stored. It leaves this page only when the owner taps "Copy" or a map app,
// whose address is built at that moment by one function.

const LOCATE_PATH = "/api/locate";
const LOCATE_OPTIONS_PATH = "/api/auth/locate/options";
// Navigation targets that the owner taps, never fetched by the page; the
// only https URLs of this block.
const LOCATE_APPLE_MAPS_URL = "https://maps.apple.com/";
const LOCATE_GOOGLE_MAPS_URL = "https://www.google.com/maps/search/";
const LOCATE_TAILNET_TEXT = "The position can be asked only on your own network.";
const LOCATE_WAITING_TEXT = "Looking for the position, up to 15 seconds";
const locateSection = document.querySelector("section.locate");
const locateLine = locateSection.querySelector(".locate-line");
const locateOff = locateSection.querySelector(".off-here");
const locateOn = locateSection.querySelector(".fold-on");
const locateBefore = locateSection.querySelector(".locate-before");
const locateButton = locateSection.querySelector(".locate-start");
const locateAnswer = locateSection.querySelector(".locate-answer");
const locatePositionNode = locateSection.querySelector(".locate-position");
const locatePrecision = locateSection.querySelector(".locate-precision");
const locateCopyButton = locateSection.querySelector(".locate-copy");
const locateMapsButton = locateSection.querySelector(".locate-maps");
const locateGoogleButton = locateSection.querySelector(".locate-google");
const locateAgainButton = locateSection.querySelector(".locate-again");
const locateWaiting = locateSection.querySelector(".locate-waiting");
const locateFeedback = locateSection.querySelector(".locate-feedback");
// The last answer, in memory only until the next request, the end of the session or of the page:
// { lat, lon, at } or null.
let locatePosition = null;
// The request whose answer may be shown, or null.
let locateAsked = null;

function clearLocatePosition() {
  locatePosition = null;
  setText(locatePositionNode, " ");
  setText(locatePrecision, " ");
  locateAnswer.hidden = true;
}

function showLocateBefore() {
  locateAsked = null;
  clearLocatePosition();
  locateBefore.hidden = false;
  locateWaiting.hidden = true;
  renderLocate();
}

// The row and its button; what is shown of a position does not depend on the PC any more.
function renderLocate() {
  const off = access.locate === "off";
  const why = access.locate === "tailnet_only" ? LOCATE_TAILNET_TEXT : passkeyRefusal();
  locateOff.hidden = !off;
  locateOn.hidden = off;
  locateButton.disabled = why !== null || running.has("locate");
  locateAgainButton.disabled = locateButton.disabled;
  if (off) {
    setText(locateLine, OFF_SHORT_TEXT);
  } else if (locatePosition !== null) {
    setText(locateLine, "Position found " + whenText(locatePosition.at));
    setText(locatePrecision, "Within " + locatePosition.within + " m, " + datedText(locatePosition.at));
  } else {
    setText(locateLine, "Only when you ask, never stored");
  }
  offReason(locateFeedback, why);
}

function locateFailed(status, result) {
  showLocateBefore();
  if (sessionEnded(result)) {
    return;
  }
  const reasons = {
    not_found: OFF_HERE_TEXT,
    locate_tailnet_only: LOCATE_TAILNET_TEXT,
    locate_unavailable: "The PC has no location service (is GeoClue installed and running?)",
    locate_denied: "The PC's location service refused soos-remote (see the GeoClue settings)",
    locate_timeout: "No position within 15 seconds. The Wi-Fi of the PC may be off.",
    locate_no_fix: "The location service gave no usable position",
    locate_busy: "A position is already being looked up",
    rate_limited: "Please wait a few seconds before asking again",
    forbidden: "Request refused",
  };
  setText(locateFeedback, reasonFor(result, reasons, "Locate refused (" + status + ")"));
}

function showLocatePosition(body) {
  const lat = body.latitude;
  const lon = body.longitude;
  if (
    typeof lat !== "number" ||
    typeof lon !== "number" ||
    !(lat >= -90 && lat <= 90) ||
    !(lon >= -180 && lon <= 180) ||
    typeof body.accuracy_m !== "number" ||
    typeof body.fixed_at !== "number"
  ) {
    showLocateBefore();
    setText(locateFeedback, "The PC sent an unreadable position");
    return;
  }
  const at = body.fixed_at * 1000;
  locatePosition = { lat: lat, lon: lon, at: at, within: Math.round(body.accuracy_m) };
  setText(locatePositionNode, lat.toFixed(6) + ", " + lon.toFixed(6));
  locateAnswer.hidden = false;
  locateWaiting.hidden = true;
  setText(locateFeedback, " ");
  renderLocate();
}

function requestLocate() {
  if (!browserCapabilities().webauthn) {
    setText(locateFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(locateFeedback, " ");
  askFirst(
    {
      title: "Ask for the position?",
      text: "The PC looks up where it is, once.",
      button: "Ask with my passkey",
      purpose: "locate",
    },
    function () {
      showLocateBefore();
      const asked = {};
      locateAsked = asked;
      return postJson(LOCATE_OPTIONS_PATH, "locate-options")
        .then(function (options) {
          if (locateAsked !== asked) {
            return null;
          }
          if (options.status !== 200) {
            locateFailed(options.status, options.result);
            return null;
          }
          return getAssertion(options.body, true).then(function (credential) {
            locateBefore.hidden = true;
            locateWaiting.hidden = false;
            setText(locateFeedback, LOCATE_WAITING_TEXT);
            return postJson(LOCATE_PATH, "locate", assertionBody(credential)).then(function (outcome) {
              if (locateAsked !== asked) {
                return;
              }
              if (outcome.status === 200 && outcome.result === "located") {
                showLocatePosition(outcome.body);
              } else {
                locateFailed(outcome.status, outcome.result);
              }
            });
          });
        })
        .catch(function (error) {
          if (locateAsked !== asked) {
            return;
          }
          showLocateBefore();
          setText(locateFeedback, failureText(error, PASSKEY_ERROR_TEXTS, "Locate cancelled or failed"));
        });
    }
  );
}

// Built only on this tap, from the position in memory. WebKit on iPhone and iPad has no geo:.
function openLocateInMaps(event) {
  if (locatePosition === null) {
    return;
  }
  const lat = locatePosition.lat.toFixed(6);
  const lon = locatePosition.lon.toFixed(6);
  const point = lat + "," + lon;
  let link = browserCapabilities().homeScreen
    ? LOCATE_APPLE_MAPS_URL + "?ll=" + point + "&q=" + point
    : "geo:" + point + "?q=" + point;
  if (event.currentTarget === locateGoogleButton) {
    link = LOCATE_GOOGLE_MAPS_URL + "?api=1&query=" + lat + "%2C" + lon;
  }
  window.location.assign(link);
}

function copyLocatePosition() {
  if (locatePosition === null) {
    return;
  }
  navigator.clipboard.writeText(locatePositionNode.textContent).then(
    function () {
      say("Position copied");
    },
    function () {
      setText(locateFeedback, "This browser did not copy it: select the position above");
    }
  );
}

setText(locateMapsButton, browserCapabilities().homeScreen ? "Apple Maps" : "Open in maps");
locateCopyButton.hidden = !("clipboard" in navigator);
locateButton.addEventListener("click", withSession(requestLocate));
locateAgainButton.addEventListener("click", withSession(requestLocate));
locateCopyButton.addEventListener("click", copyLocatePosition);
locateMapsButton.addEventListener("click", openLocateInMaps);
locateGoogleButton.addEventListener("click", openLocateInMaps);
// --- end locate this PC

// --- sign in / sign out (internet access through Tailscale Funnel)

// The automatic passkey prompt (ADR 2026-12-20). Two triggers arm one attempt each, never a loop:
// the page opens on the sign-in screen (not on an #enroll= landing), or the session ended, unless
// an automatic sign-in opened it less than AUTO_SIGN_IN_REPEAT_MS ago.
// Sign out arms nothing until the next sign-in.
function armAutoSignIn(wasSignedOut, message) {
  const firstScreen = autoSignInFirstScreen;
  autoSignInFirstScreen = false;
  if (autoSignInSuppressed) {
    autoSignInArmed = false;
    return;
  }
  const sessionEnd = wasSignedOut === false && Date.now() - autoSignInAt >= AUTO_SIGN_IN_REPEAT_MS;
  if (firstScreen ? autoSignInOnLanding : sessionEnd) {
    autoSignInArmed = true;
    autoSignInText = message || " ";
  }
}

// Runs the armed attempt on a visible page; without WebAuthn, or with a ceremony in flight, it is
// dropped.
function runAutoSignIn() {
  if (!autoSignInArmed) {
    return;
  }
  if (loginPending || !browserCapabilities().webauthn) {
    autoSignInArmed = false;
    return;
  }
  if (document.visibilityState !== "visible") {
    return;
  }
  autoSignInArmed = false;
  requestLogin(true);
}

function settleAutoSignIn() {
  autoSignInFirstScreen = false;
  autoSignInArmed = false;
}

// The sign-in ceremony, from the button or automatic (`automatic === true`). A browser that wants a
// gesture and an owner who cancels both reject with NotAllowedError: no error for an automatic one.
function requestLogin(automatic) {
  if (!browserCapabilities().webauthn) {
    setText(loginFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  if (loginPending) {
    return;
  }
  loginPending = true;
  loginButton.disabled = true;
  setText(loginFeedback, PASSKEY_PROMPTS.login);
  beforeDeadline(
    postJson(LOGIN_OPTIONS_PATH, "login-options"),
    Date.now() + LOGIN_REQUEST_TIMEOUT_MS,
    LOGIN_TIMEOUT_TEXT,
  )
    .then(function (options) {
      if (options.status !== 200) {
        throw fixedError(reasonFor(options.result, {}, "Sign-in refused (" + options.status + ")"));
      }
      return getAssertion(options.body, false);
    })
    .then(function (credential) {
      return beforeDeadline(
        postJson(LOGIN_PATH, "login", assertionBody(credential)),
        Date.now() + LOGIN_REQUEST_TIMEOUT_MS,
        LOGIN_TIMEOUT_TEXT,
      );
    })
    .then(function (outcome) {
      if (outcome.status !== 200) {
        throw fixedError(reasonFor(outcome.result, {}, "Sign-in refused (" + outcome.status + ")"));
      }
      autoSignInSuppressed = false;
      if (automatic === true) {
        autoSignInAt = Date.now();
      }
      setText(loginFeedback, " ");
      resume();
    })
    .catch(function (error) {
      if (automatic === true && error && error.fixed !== true && error.name === "NotAllowedError") {
        setText(loginFeedback, autoSignInText);
        return;
      }
      setText(loginFeedback, failureText(error, PASSKEY_ERROR_TEXTS, "Sign-in cancelled"));
    })
    .finally(function () {
      // The deadline above does not know the sheet.
      if (check !== null && check.purpose === "login") {
        endCheck(check);
      }
    })
    .finally(function () {
      loginPending = false;
      loginButton.disabled = !browserCapabilities().webauthn;
    });
}

// Sign out also stops this phone's notifications (review RWEB-02). Best effort: the logout is
// always sent. It never registers a worker: register() may never settle.
function dropPushSubscription() {
  if (!pushSupported()) {
    return Promise.resolve(null);
  }
  const lookup =
    pushRegistration !== null
      ? registerServiceWorker()
      : Promise.resolve()
          .then(function () {
            return navigator.serviceWorker.getRegistration();
          })
          .then(function (registration) {
            return registration || null;
          });
  return lookup
    .then(function (registration) {
      return registration === null ? null : registration.pushManager.getSubscription();
    })
    .then(function (subscription) {
      if (subscription === null) {
        return null;
      }
      const endpoint = subscription.endpoint;
      subscription.unsubscribe().catch(function () {
        return false;
      });
      return postJson(PUSH_UNSUBSCRIBE_PATH, "push-unsubscribe", { endpoint: endpoint });
    })
    .catch(function () {
      return null;
    });
}

function requestLogout() {
  // An explicit Sign out never opens the passkey prompt by itself (GitHub #893).
  autoSignInSuppressed = true;
  autoSignInArmed = false;
  dropPushSubscription()
    .then(function () {
      return postJson(LOGOUT_PATH, "logout");
    })
    .finally(function () {
      showLogin("Signed out");
    })
    .then(function (outcome) {
      if (outcome.status !== 200) {
        throw fixedError(" ");
      }
    })
    .catch(function () {
      setText(loginFeedback, "The PC did not confirm: this phone may still be signed in. Open the page again to sign out.");
    });
}

function askLogout() {
  askFirst(
    {
      title: "Sign out?",
      text: "This phone stops showing your PC until you sign in again. Its notifications are turned off.",
      button: "Sign out",
      danger: true,
    },
    requestLogout
  );
}

// --- passkey enrollment (tailnet only, with a code from `soos-remote enroll-code`)

// The transports the browser reports for a new passkey (known names only, at most 8);
// an old browser without `getTransports`, or one that throws, sends none.
function credentialTransports(response) {
  if (typeof response.getTransports === "function") {
    try {
      const reported = response.getTransports();
      if (!Array.isArray(reported)) {
        return [];
      }
      return reported
        .filter(function (name) {
          return typeof name === "string" && PASSKEY_TRANSPORTS.indexOf(name) !== -1;
        })
        .slice(0, MAX_REGISTER_TRANSPORTS);
    } catch (error) {
      return [];
    }
  }
  return [];
}

// The button works only for a whole code; the PC checks it.
function renderEnroll() {
  const whole = ENROLL_CODE_PATTERN.test(enrollCode.value.trim());
  enrollButton.disabled = !(whole && browserCapabilities().webauthn);
}

function requestEnroll() {
  if (!browserCapabilities().webauthn) {
    setText(enrollFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  const code = enrollCode.value.trim();
  setText(enrollFeedback, " ");
  waitForPasskey("enroll");
  const asked = check;
  enrollButton.disabled = true;
  postJson(REGISTER_OPTIONS_PATH, "register-options", { code: code })
    .then(function (options) {
      if (options.status !== 200) {
        throw fixedError(reasonFor(options.result, {}, "Enrollment refused (" + options.status + ")"));
      }
      if (!browserCapabilities().webauthn) {
        throw fixedError(PASSKEY_UNSUPPORTED_TEXT);
      }
      const o = options.body;
      return answered(
        asked,
        navigator.credentials.create({
          publicKey: {
            rp: { id: o.rp_id, name: "soos" },
            user: { id: fromBase64Url(o.user_id), name: "soos", displayName: "soos" },
            challenge: fromBase64Url(o.challenge),
            pubKeyCredParams: [{ type: "public-key", alg: -7 }],
            authenticatorSelection: {
              authenticatorAttachment: "platform",
              residentKey: "required",
              requireResidentKey: true,
              userVerification: "required",
            },
            attestation: "none",
            hints: ["client-device"],
            excludeCredentials: o.exclude_credentials.map(function (id) {
              return { type: "public-key", id: fromBase64Url(id) };
            }),
            timeout: o.timeout_ms,
          },
          signal: signalOf(asked),
        })
      );
    })
    .then(function (credential) {
      const response = credential.response;
      return postJson(REGISTER_PATH, "register", {
        id: toBase64Url(credential.rawId),
        client_data_json: toBase64Url(response.clientDataJSON),
        attestation_object: toBase64Url(response.attestationObject),
        transports: credentialTransports(response),
      });
    })
    .then(function (outcome) {
      if (outcome.status !== 200) {
        throw fixedError(reasonFor(outcome.result, {}, "Enrollment refused (" + outcome.status + ")"));
      }
      enrollCode.value = "";
      say("This phone is linked");
      leaveEnroll();
      resume();
    })
    .catch(function (error) {
      setText(enrollFeedback, failureText(error, ENROLL_ERROR_TEXTS, "Enrollment cancelled"));
    })
    .finally(function () {
      endCheck(asked);
      renderEnroll();
    });
}

// "Add a passkey" in Settings; over the Internet the screen says why it cannot be done here.
function openEnroll() {
  scene.change(function () {
    showPanel("enroll");
  });
}

function leaveEnroll() {
  enrollLanding = false;
  scene.change(function () {
    showPanel(signedOut ? "login" : openTab);
  });
}

// --- pairing link of `soos-remote phone` (GitHub #735)
// The QR code opens /#enroll=<code>. The fragment is read once and always dropped in place: the code
// only fills the field. The link to the Android app carries the origin of the page only.

const ANDROID_APK_URL = "https://github.com/soos-security/soos/releases/latest/download/soos-android.apk";
const OPEN_IN_APP_TEXT = "Open in the soos app";
const ENROLL_FRAGMENT = "#enroll=";
const ENROLL_FRAGMENT_PATTERN = /^#enroll=[0-9A-Za-z-]{1,16}$/;
// Ten characters, with or without the dash in the middle.
const ENROLL_CODE_PATTERN = /^[0-9A-Za-z]{5}-?[0-9A-Za-z]{5}$/;

// True once the page was opened by a pairing link.
let enrollLanding = false;

// Returns true on an #enroll= landing, after pre-filling a well-formed code, dropping the
// fragment and showing the link to the Android app.
function readEnrollLanding() {
  const hash = window.location.hash;
  if (!hash.startsWith(ENROLL_FRAGMENT)) {
    return false;
  }
  if (ENROLL_FRAGMENT_PATTERN.test(hash)) {
    enrollCode.value = hash.slice(ENROLL_FRAGMENT.length);
  }
  window.history.replaceState(null, "", window.location.pathname + window.location.search);
  openInAppLink.setAttribute(
    "href",
    "intent://pair?origin=" +
      encodeURIComponent(window.location.origin) +
      "#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=" +
      encodeURIComponent(ANDROID_APK_URL) +
      ";end",
  );
  setText(openInAppLink, OPEN_IN_APP_TEXT);
  pairingSection.hidden = false;
  enrollLanding = true;
  return true;
}

// "Link this phone" with its code field, or, where the PC takes no code (over the Internet), why
// the phone cannot be linked from here.
function showPairingMode(enrollment) {
  enrollForm.hidden = !enrollment;
  enrollInternet.hidden = enrollment;
}

// The two other fragments, exact: "#activity" from a tapped notification, and "#r=" with the corner
// of the screen in pixels, from the soos app for Android; it stays for a reload.
function readFragment() {
  const hash = window.location.hash;
  const radius = /^#r=([0-9]{1,2})$/.exec(hash);
  if (hash === "#activity") {
    window.history.replaceState(null, "", window.location.pathname + window.location.search);
    showPanel("activity");
  } else if (radius !== null && Number(radius[1]) <= 80) {
    scene.corner(Number(radius[1]));
  }
}

// --- push notifications (iPhone home-screen app or a supporting browser)

const PUSH_REASONS = {
  unsupported_push_service:
    "The PC does not accept this browser's push service (Edge on a computer, for example): use Chrome, Firefox, Safari or Samsung Internet for notifications",
  too_many_subscriptions:
    "Four devices already receive notifications: remove one on the PC (soos-remote push list, then push remove N)",
  no_subscriptions: "No device receives notifications yet",
  push_disabled: "Notifications are off on the PC (push_notifications in remote.toml)",
  store_unavailable: "The notification store is unavailable on the PC",
  rate_limited: "Please wait a moment and try again",
  unavailable: "Notifications are unavailable on the PC",
};

const PUSH_SERVICES = {
  apple: "Apple",
  google: "Android / Chrome (Google)",
  mozilla: "Firefox (Mozilla)",
};

// What is known of this phone: "on" (permission given, subscription made with the key of this
// PC, accepted by the PC), "off", or null when it cannot be told yet.
let phonePush = null;

function pushSupported() {
  const caps = browserCapabilities();
  return caps.serviceWorker && caps.push && caps.notifications;
}

function pushUnsupportedText(fallback) {
  const caps = browserCapabilities();
  if (caps.homeScreen && !caps.standalone) {
    return PUSH_HOME_SCREEN_TEXT;
  }
  if (!caps.serviceWorker) {
    return PUSH_NO_WORKER_TEXT;
  }
  return fallback;
}

function registerServiceWorker() {
  if (!pushSupported()) {
    return Promise.resolve(null);
  }
  if (pushRegistration !== null) {
    return Promise.resolve(pushRegistration);
  }
  const registering = navigator.serviceWorker.register(SERVICE_WORKER_PATH, { scope: "/" });
  return registering
    .then(function (registration) {
      pushRegistration = registration;
      return registration;
    })
    .catch(function () {
      return null;
    });
}

// The registration with an active worker, or null after SERVICE_WORKER_READY_TIMEOUT_MS: the timer is
// armed first, because register() may never settle.
function readyRegistration() {
  if (!pushSupported()) {
    return Promise.resolve(null);
  }
  return new Promise(function (resolve) {
    const timer = setTimeout(function () {
      resolve(null);
    }, SERVICE_WORKER_READY_TIMEOUT_MS);
    function settle(registration) {
      clearTimeout(timer);
      resolve(registration);
    }
    registerServiceWorker()
      .then(function (registration) {
        if (registration === null) {
          settle(null);
          return;
        }
        if (registration.active) {
          settle(registration);
          return;
        }
        navigator.serviceWorker.ready.then(settle, function () {
          settle(null);
        });
      })
      .catch(function () {
        settle(null);
      });
  });
}

// "same" | "different" | "unknown": "unknown" when the browser does not expose
// options.applicationServerKey (or the PC key is missing); such a subscription is kept.
function serverKeyMatch(subscription, publicKey) {
  const own = subscription.options ? subscription.options.applicationServerKey : null;
  if (!own || typeof publicKey !== "string") {
    return "unknown";
  }
  const a = new Uint8Array(own);
  const b = new Uint8Array(fromBase64Url(publicKey));
  if (a.length !== b.length) {
    return "different";
  }
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) {
      return "different";
    }
  }
  return "same";
}

// How the last notification ended, or null (GitHub #568): "delivered" is only what the push
// service accepted; the receipt of the phone says that it got it.
function lastPushText(view) {
  if (view.sender === "unavailable") {
    return "The push sender is not running on the PC";
  }
  if (view.last_delivery === "rejected") {
    return "The push service refused the last notification";
  }
  if (view.last_delivery === "failed") {
    return "The last notification could not be sent";
  }
  if (view.last_delivery !== "delivered") {
    return null;
  }
  const receipt = view.receipt;
  if (!receipt || typeof receipt.unix_ms !== "number") {
    return "The push service accepted the last notification; the phone does not confirm receipt";
  }
  const at = datedText(receipt.unix_ms);
  if (receipt.current === true) {
    return view.devices && view.devices.length > 1
      ? "Every device confirmed the last notification, latest at " + at
      : "Last one delivered " + at;
  }
  return "The push service accepted the last notification; not yet confirmed by the phone (last delivered to the phone at " + at + ")";
}

// The first line of the card.
function pushStateText(view, unsupported) {
  const caps = browserCapabilities();
  if (view === null) {
    return answering || latest === null ? STATE_LINES.unknown : SILENT_TEXT;
  }
  if (view.state === "disabled") {
    return OFF_HERE_TEXT;
  }
  if (!pushSupported()) {
    return caps.homeScreen && !caps.standalone
      ? "On iPhone they need the home-screen app."
      : unsupported;
  }
  if (view.state !== "active") {
    return view.reason === "store_missing"
      ? "The notification store was removed on the PC: run soos-remote push reset"
      : "Notifications are unavailable on the PC";
  }
  if (phonePush === "on") {
    const back = offlineView !== null && offlineView.state === "active" ? "the PC back online, " : "";
    return (
      "Failed passwords, unlocks over the Internet, the intruder alarm, " + back + "passkey changes."
    ).replace(/, passkey changes\.$/, " and passkey changes.");
  }
  return phonePush === null && access.session_required === true && access.session !== true
    ? "Sign in to see whether this phone receives them."
    : "Know at once when someone tries a password on your PC.";
}

function dateText(unixS) {
  return typeof unixS === "number"
    ? new Date(unixS * 1000).toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" })
    : "?";
}

function renderPush(view) {
  pushView = view;
  const active = view !== null && view.state === "active" && !signedOut;
  const usable = active && pushSupported();
  const caps = browserCapabilities();
  setText(pushStateNode, pushStateText(view, pushUnsupportedText(PUSH_UNSUPPORTED_TEXT)));
  pushSteps.hidden = !(caps.homeScreen && !caps.standalone && view !== null && view.state !== "disabled");
  const last = usable && phonePush === "on" ? lastPushText(view) : null;
  setText(pushLast, last === null ? " " : last);
  pushLast.hidden = last === null;
  pushLast.classList.toggle("is-good", last !== null && view.receipt && view.receipt.current === true && view.last_delivery === "delivered");
  pushEnableButton.hidden = !(usable && phonePush === "off");
  pushTestButton.hidden = !(usable && phonePush === "on");
  pushDisableButton.hidden = pushTestButton.hidden;
  pushTestButton.parentElement.hidden = pushTestButton.hidden;
  const devices = active && Array.isArray(view.devices) ? view.devices : [];
  clearChildren(pushDevices);
  devices.forEach(function (device) {
    const item = document.createElement("li");
    setText(item, labelOf(PUSH_SERVICES, device.service, "Unknown service") + ", " + dateText(device.created_unix_s));
    pushDevices.appendChild(item);
  });
  setText(pushCount, devices.length === 1 ? "1 device receives them" : devices.length + " devices receive them");
  pushList.hidden = devices.length === 0;
  pushHint.hidden = devices.length === 0;
}

function setPhonePush(state) {
  phonePush = state;
  renderPush(pushView);
}

// Learns whether this phone receives notifications, and keeps the PC in sync with its subscription:
// one made with an older key (after soos-remote push reset) is dropped here; one whose key the
// browser does not expose is kept and sent again.
function syncSubscription(view) {
  if (view.state !== "active" || !pushSupported()) {
    return;
  }
  if (Notification.permission !== "granted") {
    setPhonePush("off");
    return;
  }
  registerServiceWorker()
    .then(function (registration) {
      return registration === null ? null : registration.pushManager.getSubscription();
    })
    .then(function (subscription) {
      if (subscription === null) {
        setPhonePush("off");
        return null;
      }
      if (serverKeyMatch(subscription, view.public_key) === "different") {
        return subscription.unsubscribe().then(function () {
          setPhonePush("off");
          setText(pushFeedback, "Notifications must be re-enabled on this phone");
        });
      }
      // Without a session the PC would refuse it: then nothing is said about this phone.
      if (access.session_required === true && access.session !== true) {
        setPhonePush(null);
        return null;
      }
      return postJson(PUSH_SUBSCRIBE_PATH, "push-subscribe", subscription.toJSON()).then(function (outcome) {
        setPhonePush(outcome.status === 200 ? "on" : null);
      });
    })
    .catch(function () {
      setPhonePush(null);
    });
}

function fetchPush() {
  getJson(PUSH_PATH, fetchPush)
    .then(function (view) {
      if (!signedOut) {
        renderPush(view);
        syncSubscription(view);
      }
    })
    .catch(function () {
      renderPush(null);
    });
}

// The permission request is the first step of the tap (browsers require a user gesture).
async function enableNotifications() {
  if (!pushSupported()) {
    setText(pushFeedback, pushUnsupportedText(PUSH_UNSUPPORTED_TEXT));
    return;
  }
  if (pushView === null || pushView.state !== "active" || typeof pushView.public_key !== "string") {
    setText(pushFeedback, "Notifications are unavailable on the PC");
    return;
  }
  const publicKey = pushView.public_key;
  setText(pushFeedback, " ");
  try {
    const permission = await Notification.requestPermission();
    if (permission !== "granted") {
      setText(pushFeedback, PUSH_BLOCKED_TEXT);
      return;
    }
    // Off only from a granted permission on, never for an open permission prompt.
    pushEnableButton.disabled = true;
    const deadline = Date.now() + SERVICE_WORKER_READY_TIMEOUT_MS;
    const registration = await readyRegistration();
    if (registration === null) {
      setText(pushFeedback, PUSH_WORKER_FAILED_TEXT);
      return;
    }
    const subscription = await beforeDeadline(
      registration.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: fromBase64Url(publicKey),
      }),
      deadline,
      PUSH_SLOW_TEXT
    );
    const outcome = await beforeDeadline(
      postJson(PUSH_SUBSCRIBE_PATH, "push-subscribe", subscription.toJSON()).catch(function () {
        throw fixedError(PUSH_UNREACHABLE_TEXT);
      }),
      deadline,
      PUSH_TIMEOUT_TEXT
    );
    if (outcome.status !== 200) {
      if (outcome.result === "unsupported_push_service") {
        // The PC refuses this browser's push service (Edge on a computer): drop it here too.
        subscription.unsubscribe().catch(function () {
          return false;
        });
      }
      throw fixedError(reasonFor(outcome.result, PUSH_REASONS, "Refused (" + outcome.status + ")"));
    }
    say("Notifications are on");
  } catch (error) {
    setText(pushFeedback, failureText(error, PUSH_ERROR_TEXTS, "Notifications not enabled"));
  } finally {
    pushEnableButton.disabled = false;
    fetchPush();
  }
}

function sendTestNotification() {
  pushTestButton.disabled = true;
  setText(pushFeedback, " ");
  postJson(PUSH_TEST_PATH, "push-test")
    .then(function (outcome) {
      if (outcome.status === 202) {
        say("Test sent, look at your notifications");
      } else if (!sessionEnded(outcome.result)) {
        setText(pushFeedback, reasonFor(outcome.result, PUSH_REASONS, "Refused (" + outcome.status + ")"));
      }
    })
    .catch(function () {
      setText(pushFeedback, SILENT_TEXT);
    })
    .finally(function () {
      pushTestButton.disabled = false;
      setTimeout(fetchPush, 3000);
    });
}

function disableNotifications() {
  if (!pushSupported()) {
    setText(pushFeedback, pushUnsupportedText(PUSH_UNSUPPORTED_TEXT));
    return;
  }
  pushDisableButton.disabled = true;
  setText(pushFeedback, " ");
  registerServiceWorker()
    .then(function (registration) {
      return registration === null ? null : registration.pushManager.getSubscription();
    })
    .then(function (subscription) {
      if (subscription === null) {
        setText(pushFeedback, "This phone has no subscription");
        return null;
      }
      const endpoint = subscription.endpoint;
      return subscription.unsubscribe().then(function () {
        return postJson(PUSH_UNSUBSCRIBE_PATH, "push-unsubscribe", { endpoint: endpoint });
      });
    })
    .then(function (outcome) {
      if (outcome && outcome.status === 200) {
        say("Notifications are off on this phone");
      } else if (outcome) {
        setText(pushFeedback, reasonFor(outcome.result, PUSH_REASONS, "Refused (" + outcome.status + ")"));
      }
    })
    .catch(function () {
      setText(pushFeedback, "Notifications not turned off");
    })
    .finally(function () {
      pushDisableButton.disabled = false;
      fetchPush();
    });
}

// A tapped notification brings the open page to the front with one fixed word (sw.js).
function watchNotificationTaps() {
  if (!pushSupported()) {
    return;
  }
  navigator.serviceWorker.addEventListener("message", function (event) {
    if (event.data !== "activity") {
      return;
    }
    if (signedOut) {
      openTab = "activity";
    } else if (shownPanel !== "activity") {
      showTab("activity");
    }
  });
}

// --- passkeys (GitHub #478)

const PASSKEY_BACKUP_LABELS = {
  synced: "synced",
  sync_capable: "sync-capable, not backed up",
  device_bound: "this device only",
};
const passkeysSummary = passkeysSection.querySelector(".passkeys-summary");
const passkeysList = passkeysSection.querySelector(".passkeys-list");
const passkeysHint = passkeysSection.querySelector(".passkeys-hint");
const passkeyTemplate = document.querySelector(".passkey-template");

// Number, fingerprint, backup class and registration time of every passkey, as
// `soos-remote passkeys list` prints them; nothing else is ever received.
function renderPasskeys(view) {
  const passkeys = view && Array.isArray(view.passkeys) ? view.passkeys : [];
  clearChildren(passkeysList);
  let text = " ";
  if (view === null) {
    text = answering || latest === null ? "The passkeys could not be read" : SILENT_TEXT;
  } else if (access.session_required === false) {
    text = "Passkeys are not set up on this PC";
  } else if (passkeys.length === 0) {
    text = NO_PASSKEY_TEXT;
  }
  setText(passkeysSummary, text);
  passkeys.forEach(function (entry) {
    const item = passkeyTemplate.content.cloneNode(true).firstElementChild;
    const number = typeof entry.number === "number" ? entry.number : "?";
    const fingerprint = typeof entry.fingerprint === "string" ? entry.fingerprint : "?";
    const backup = labelOf(PASSKEY_BACKUP_LABELS, entry.backup, "backup unknown");
    setText(item.querySelector(".row-title"), "Passkey " + number);
    setText(item.querySelector(".row-line"), fingerprint + ", " + backup + ", " + dateText(entry.created_unix_s));
    passkeysList.appendChild(item);
  });
  passkeysHint.hidden = passkeys.length === 0;
}

function fetchPasskeys() {
  if (signedOut) {
    return;
  }
  getJson(PASSKEYS_PATH, fetchPasskeys)
    .then(function (view) {
      if (!signedOut) {
        renderPasskeys(view);
      }
    })
    .catch(function () {
      renderPasskeys(null);
    });
}

// --- live camera view (ADR 2026-10-07)

const CAMERA_PATH = "/api/camera";
const CAMERA_OPTIONS_PATH = "/api/auth/camera/options";
const CAMERA_START_PATH = "/api/camera/start";
const CAMERA_STOP_PATH = "/api/camera/stop";
const CAMERA_BOUNDARY = "--soosframe";
// Largest JPEG part accepted (the server never sends more).
const CAMERA_MAX_PART_BYTES = 524288;
// Largest amount of unparsed stream bytes kept; beyond it the view is aborted.
const CAMERA_MAX_BUFFER_BYTES = 1048576;
const CAMERA_STREAM_PATTERN = /^\/api\/camera\/stream\/[A-Za-z0-9_-]{43}$/;
const CAMERA_STARTING_TEXT = "Starting the camera…";
const CAMERA_LIVE_TEXT = "The camera light of the PC is on. Nothing is recorded.";
const CAMERA_TAILNET_TEXT = "The camera view works only on your own network.";
// The PC may need 2 s to end a view that a slow phone reads.
const CAMERA_FREE_MS = 3000;
const CAMERA_BUSY_TEXT = "A camera view is already open on the PC.";
const CAMERA_UNLOCKED_TEXT =
  "The camera view works only while the PC is locked, so nobody is watched at their desk.";
const CAMERA_UNSUPPORTED_TEXT =
  "This browser cannot show the live camera view (no streamed download or image decoding): use Safari, Chrome, Firefox or Samsung Internet";
// Stage class of the landscape mode: the picture turned by 90 degrees fills a phone held
// sideways. Portrait, the picture as the camera takes it, has no class.
const CAMERA_LANDSCAPE_CLASS = "camera-landscape";

const CAMERA_REASONS = {
  camera_refused:
    "The PC refused the camera view (check the [preview] settings and that you are logged in at the PC)",
  camera_unavailable: "The camera of the PC is unavailable, try again",
  camera_format_unsupported: "The camera format of the PC is not supported",
  view_in_progress: CAMERA_BUSY_TEXT,
  camera_tailnet_only: CAMERA_TAILNET_TEXT,
  camera_disabled:
    "The camera view is off on the PC (camera_view in remote.toml, or the soos kill switch)",
  session_unlocked: CAMERA_UNLOCKED_TEXT,
  no_session: "Nobody is signed in on the PC.",
  view_token_rejected: "The camera view expired, start it again",
  passkey_rejected: "The passkey was not accepted, try again",
  device_bound_required:
    "The camera view needs a device-bound passkey or security key (device_bound_actions in remote.toml)",
};

const viewerSection = document.querySelector("section.viewer");
const cameraStage = document.querySelector(".camera-stage");
const cameraCanvas = cameraStage.querySelector(".camera-canvas");
const cameraLeft = cameraStage.querySelector(".camera-left");
const cameraExpand = cameraStage.querySelector(".camera-expand");
const cameraExit = cameraStage.querySelector(".camera-exit");
const cameraTurn = cameraStage.querySelector(".camera-turn");
const cameraTurnLabel = cameraStage.querySelector(".camera-turn-label");
const cameraHalt = cameraStage.querySelector(".camera-halt");
const cameraTitle = viewerSection.querySelector(".camera-title");
const cameraStateLine = viewerSection.querySelector(".camera-state");
const cameraOff = viewerSection.querySelector(".off-here");
const startButton = viewerSection.querySelector(".camera-start");
const cameraStop = viewerSection.querySelector(".camera-stop");
const lockForView = viewerSection.querySelector(".lock-for-view");
const cameraFeedback = viewerSection.querySelector(".camera-feedback");

let cameraNow = null;
// Until then a view that the PC still counts is the one that ended here.
let cameraFreeAt = 0;
let cameraController = null;
let cameraDecoding = false;
// True from the first picture of a view to its end, and when the PC ends the view.
let cameraShown = false;
let cameraEndsAt = 0;
// True in landscape mode; kept for the page lifetime, never stored.
let cameraLandscape = false;
let cameraFull = false;

function cameraReason(result, status) {
  return reasonFor(result, CAMERA_REASONS, "Camera view refused (" + status + ")");
}

// Applies the current mode; the button names the mode it switches to.
function applyCameraOrientation() {
  cameraStage.classList.toggle(CAMERA_LANDSCAPE_CLASS, cameraLandscape);
  setText(cameraTurnLabel, cameraLandscape ? "Portrait" : "Landscape");
  cameraTurn.setAttribute("aria-label", cameraLandscape ? "Switch to portrait mode" : "Switch to landscape mode");
}

function toggleCameraOrientation() {
  cameraLandscape = !cameraLandscape;
  applyCameraOrientation();
}

function fullscreenElement() {
  return document.fullscreenElement || document.webkitFullscreenElement || null;
}

// The caller writes `cameraFull` first; `apply` reads the CURRENT flag, so a quick exit and
// re-entry cannot leave a stale overlay.
function withViewTransition(apply) {
  const reduce = typeof window.matchMedia === "function"
    && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (reduce || typeof document.startViewTransition !== "function") {
    apply();
    return;
  }
  try {
    const transition = document.startViewTransition(apply);
    // A skipped transition rejects these promises: never leave them unhandled.
    [transition.ready, transition.updateCallbackDone, transition.finished].forEach(function (p) {
      if (p && typeof p.catch === "function") {
        p.catch(function () {});
      }
    });
  } catch (_) {
    apply();
  }
}

// The full-screen classes of the current `cameraFull` flag.
function applyCameraFull() {
  cameraStage.classList.toggle("camera-full", cameraFull);
  document.documentElement.classList.toggle("camera-lock", cameraFull);
  cameraExit.hidden = !cameraFull;
}

function elementFullscreenAvailable(stage) {
  return typeof (stage.requestFullscreen || stage.webkitRequestFullscreen) === "function";
}

// Full screen for the open view: a fixed overlay (iPhone Safari has no element fullscreen) and, where
// available, the fullscreen of the browser, asked inside the activation of the tap.
function enterCameraFullscreen() {
  if (cameraController === null || cameraFull) {
    return;
  }
  cameraFull = true;
  if (!elementFullscreenAvailable(cameraStage)) {
    withViewTransition(applyCameraFull);
    return;
  }
  applyCameraFull();
  const request = cameraStage.requestFullscreen || cameraStage.webkitRequestFullscreen;
  try {
    const pending = request.call(cameraStage);
    if (pending && typeof pending.catch === "function") {
      pending.catch(function () {
        // Refused by the browser: the overlay stays.
      });
    }
  } catch (_) {
    // Refused by the browser: the overlay stays.
  }
}

// `animate` is true only for a tap or Escape on the CSS overlay.
function exitCameraFullscreen(animate) {
  cameraFull = false;
  if (animate === true && !elementFullscreenAvailable(cameraStage)) {
    withViewTransition(applyCameraFull);
    return;
  }
  applyCameraFull();
  if (fullscreenElement() === cameraStage) {
    const exit = document.exitFullscreen || document.webkitExitFullscreen;
    if (typeof exit === "function") {
      try {
        const pending = exit.call(document);
        if (pending && typeof pending.catch === "function") {
          pending.catch(function () {
            // Already left.
          });
        }
      } catch (_) {
        // Already left.
      }
    }
  }
}

function toggleCameraFullscreen() {
  if (cameraFull) {
    exitCameraFullscreen(true);
  } else {
    enterCameraFullscreen();
  }
}

// The browser left its element fullscreen (Escape, system gesture): leave the overlay too.
function cameraFullscreenChanged() {
  if (cameraFull && fullscreenElement() === null) {
    exitCameraFullscreen();
  }
}

function clearCameraCanvas() {
  const context = cameraCanvas.getContext("2d");
  if (context) {
    context.clearRect(0, 0, cameraCanvas.width, cameraCanvas.height);
  }
  cameraCanvas.width = 0;
  cameraCanvas.height = 0;
}

// "120" as "Two minutes", "90" as "90 seconds".
function viewTimeText(seconds) {
  if (seconds === 60) {
    return "One minute";
  }
  if (seconds === 120) {
    return "Two minutes";
  }
  return seconds % 60 === 0 ? seconds / 60 + " minutes" : seconds + " seconds";
}

// `why`: what the button misses, or null.
function cameraSays(title, text, why) {
  const off = text === OFF_HERE_TEXT;
  setText(cameraTitle, title);
  setText(cameraStateLine, off ? " " : text);
  cameraOff.hidden = !off;
  offReason(cameraFeedback, why);
}

// What the tab shows now: the view that runs here, why there can be none, or the button of one.
function renderCamera(view) {
  const ready = "See through the PC";
  const here = cameraController !== null;
  cameraNow = view;
  startButton.hidden = here;
  startButton.disabled = true;
  cameraStop.hidden = !here;
  lockForView.hidden = true;
  cameraCanvas.hidden = !cameraShown;
  cameraExpand.hidden = !cameraShown;
  cameraStage.dataset.state = cameraShown ? "live" : "locked";
  renderCameraLeft();
  if (here) {
    const text = cameraShown ? CAMERA_LIVE_TEXT : CAMERA_STARTING_TEXT;
    cameraSays(cameraShown ? "Camera of the PC" : ready, text, null);
    return;
  }
  if (!answering || view === null) {
    cameraSays(ready, answering || latest === null ? STATE_LINES.unknown : SILENT_TEXT, null);
    return;
  }
  if (view.enabled !== true || view.reachable === false) {
    cameraSays(ready, view.enabled === true ? CAMERA_TAILNET_TEXT : OFF_HERE_TEXT, null);
    startButton.hidden = true;
    return;
  }
  const caps = browserCapabilities();
  if (!(caps.streams && caps.imageBitmap)) {
    cameraSays(ready, CAMERA_UNSUPPORTED_TEXT, null);
    startButton.hidden = true;
    return;
  }
  const streaming = view.state !== "idle" && Date.now() > cameraFreeAt;
  const unlocked = latest.state === "unlocked" && access.camera_while_unlocked === false;
  if (streaming || unlocked) {
    const text = streaming ? CAMERA_BUSY_TEXT : CAMERA_UNLOCKED_TEXT;
    cameraSays(streaming ? ready : "The PC is unlocked", text, streaming ? null : lockRefusal());
    startButton.hidden = true;
    lockForView.hidden = streaming;
    return;
  }
  if (latest.state !== "locked" && latest.state !== "unlocked") {
    cameraSays(ready, latest.state === "no_session" ? CAMERA_REASONS.no_session : STATE_LINES.unavailable, null);
    return;
  }
  const time = viewTimeText(view.max_view_s);
  const text = time + " at most. The camera light of the PC turns on, and nothing is recorded.";
  cameraSays(ready, text, passkeyRefusal());
  startButton.disabled = passkeyRefusal() !== null || running.has("cameraView");
}

// A view that is open elsewhere, or not ended yet, is asked for again a second after each answer.
let cameraAsked = null;

function followCamera() {
  if (
    shownPanel === "live" &&
    document.visibilityState === "visible" &&
    cameraController === null &&
    cameraNow !== null &&
    cameraNow !== cameraAsked &&
    cameraNow.enabled === true &&
    cameraNow.state !== "idle"
  ) {
    cameraAsked = cameraNow;
    fetchCamera();
  }
}

// "Live, 1:59 left", from the clock of this page: the PC ends the view by itself.
function renderCameraLeft() {
  cameraLeft.hidden = !cameraShown;
  const left = Math.max(0, Math.ceil((cameraEndsAt - Date.now()) / 1000));
  const seconds = String(left % 60).padStart(2, "0");
  setText(cameraLeft, cameraShown ? "Live, " + Math.floor(left / 60) + ":" + seconds + " left" : " ");
}

function fetchCamera() {
  if (signedOut) {
    return;
  }
  getJson(CAMERA_PATH, fetchCamera)
    .then(function (view) {
      if (!signedOut) {
        renderCamera(view);
      }
    })
    .catch(function () {
      renderCamera(null);
    });
}

// Draws one JPEG part; a part arriving while the previous one decodes is dropped.
function showCameraFrame(jpeg, controller) {
  if (cameraDecoding || !browserCapabilities().imageBitmap) {
    return;
  }
  cameraDecoding = true;
  createImageBitmap(new Blob([jpeg], { type: "image/jpeg" }))
    .then(function (bitmap) {
      if (cameraController !== controller) {
        bitmap.close();
        return;
      }
      if (cameraCanvas.width !== bitmap.width || cameraCanvas.height !== bitmap.height) {
        cameraCanvas.width = bitmap.width;
        cameraCanvas.height = bitmap.height;
      }
      const context = cameraCanvas.getContext("2d");
      if (context) {
        context.drawImage(bitmap, 0, 0);
      }
      bitmap.close();
      if (!cameraShown) {
        cameraShown = true;
        renderCamera(cameraNow);
        scene.refresh();
      }
    })
    .catch(function () {
      // An undecodable part is skipped; the next one replaces it.
    })
    .finally(function () {
      cameraDecoding = false;
    });
}

function asciiBytes(text) {
  const out = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i += 1) {
    out[i] = text.charCodeAt(i) & 0x7f;
  }
  return out;
}

function startsWithBytes(buffer, prefix) {
  if (buffer.length < prefix.length) {
    return false;
  }
  for (let i = 0; i < prefix.length; i += 1) {
    if (buffer[i] !== prefix[i]) {
      return false;
    }
  }
  return true;
}

function headEndOf(buffer, from) {
  for (let i = from; i + 3 < buffer.length; i += 1) {
    if (buffer[i] === 13 && buffer[i + 1] === 10 && buffer[i + 2] === 13 && buffer[i + 3] === 10) {
      return i;
    }
  }
  return -1;
}

// Reads the multipart stream: `--soosframe`, part headers, `Content-Length` digits only
// (at most CAMERA_MAX_PART_BYTES), the JPEG bytes and a CRLF; anything else aborts.
function readCameraStream(response, controller) {
  if (!browserCapabilities().streams) {
    return Promise.reject(fixedError(CAMERA_UNSUPPORTED_TEXT));
  }
  const reader = response.body.getReader();
  const opener = asciiBytes(CAMERA_BOUNDARY + "\r\n");
  const closer = asciiBytes(CAMERA_BOUNDARY + "--");
  let buffer = new Uint8Array(0);

  function append(chunk) {
    if (buffer.length + chunk.length > CAMERA_MAX_BUFFER_BYTES) {
      throw fixedError("The camera stream exceeded its bound");
    }
    const next = new Uint8Array(buffer.length + chunk.length);
    next.set(buffer, 0);
    next.set(chunk, buffer.length);
    buffer = next;
  }

  // True when the closing boundary arrived.
  function parse() {
    for (;;) {
      if (startsWithBytes(buffer, closer)) {
        return true;
      }
      if (buffer.length < opener.length) {
        return false;
      }
      if (!startsWithBytes(buffer, opener)) {
        throw fixedError("The camera stream is malformed");
      }
      const headEnd = headEndOf(buffer, opener.length);
      if (headEnd < 0) {
        if (buffer.length > 1024) {
          throw fixedError("The camera stream is malformed");
        }
        return false;
      }
      let head = "";
      for (let i = opener.length; i < headEnd; i += 1) {
        head += String.fromCharCode(buffer[i]);
      }
      let length = -1;
      head.split("\r\n").forEach(function (line) {
        const colon = line.indexOf(":");
        if (colon > 0 && line.slice(0, colon).trim().toLowerCase() === "content-length") {
          const value = line.slice(colon + 1).trim();
          if (/^[0-9]{1,7}$/.test(value)) {
            length = Number(value);
          }
        }
      });
      if (length <= 0 || length > CAMERA_MAX_PART_BYTES) {
        throw fixedError("The camera stream is malformed");
      }
      const start = headEnd + 4;
      if (buffer.length < start + length + 2) {
        return false;
      }
      const jpeg = buffer.slice(start, start + length);
      buffer = buffer.slice(start + length + 2);
      showCameraFrame(jpeg, controller);
    }
  }

  function pump() {
    return reader.read().then(function (result) {
      if (result.done) {
        return null;
      }
      append(result.value);
      if (parse()) {
        return null;
      }
      return pump();
    });
  }
  return pump();
}

// Ends the view here: the picture goes at once. `message` says why, under the button.
function endCameraView(message) {
  const controller = cameraController;
  cameraController = null;
  cameraShown = false;
  cameraFreeAt = Date.now() + CAMERA_FREE_MS;
  if (controller !== null) {
    controller.abort();
  }
  exitCameraFullscreen();
  clearCameraCanvas();
  if (message) {
    setText(cameraFeedback, message);
  }
  renderCamera(cameraNow);
  scene.refresh();
  fetchCamera();
}

// Ends the view here and asks the PC to stop it (also from a hidden or closing page).
function stopCameraView(message) {
  if (cameraController === null) {
    return;
  }
  fetch(CAMERA_STOP_PATH, {
    method: "POST",
    headers: { "X-Soos-Action": "camera-stop" },
    keepalive: true,
  }).catch(function () {
    // The PC also ends the view when the stream closes.
  });
  endCameraView(message);
}

function openCameraStream(path, lasts) {
  const controller = new AbortController();
  cameraController = controller;
  setText(cameraFeedback, " ");
  renderCamera(cameraNow);
  return fetch(path, {
    headers: { "X-Soos-Action": "camera-stream" },
    signal: controller.signal,
    cache: "no-store",
  })
    .then(function (response) {
      if (response.status !== 200) {
        return readAnswer(response).then(function (outcome) {
          throw fixedError(cameraReason(outcome.result, outcome.status));
        });
      }
      const type = response.headers.get("Content-Type") || "";
      if (type.indexOf("application/octet-stream") !== 0 || !response.body) {
        throw fixedError("The camera stream is malformed");
      }
      cameraEndsAt = Date.now() + lasts * 1000;
      return readCameraStream(response, controller);
    })
    .then(function () {
      if (cameraController === controller) {
        endCameraView("The camera view ended");
      }
    })
    .catch(function (error) {
      if (cameraController === controller) {
        endCameraView(failureText(error, {}, "The camera view ended"));
      }
    });
}

function startCameraView() {
  if (!browserCapabilities().webauthn) {
    setText(cameraFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(cameraFeedback, " ");
  const lasts = cameraNow.max_view_s;
  askFirst(
    {
      title: "Start the camera view?",
      text:
        "The camera light of the PC turns on. " +
        viewTimeText(lasts) +
        " at most, nothing is recorded.",
      button: "Start with my passkey",
      purpose: "cameraView",
    },
    function () {
      return postJson(CAMERA_OPTIONS_PATH, "camera-options")
        .then(function (options) {
          if (options.status !== 200) {
            throw fixedError(cameraReason(options.result, options.status));
          }
          return getAssertion(options.body, true);
        })
        .then(function (credential) {
          return fetch(CAMERA_START_PATH, {
            method: "POST",
            cache: "no-store",
            headers: { "X-Soos-Action": "camera-view", "Content-Type": "application/json" },
            body: JSON.stringify(assertionBody(credential)),
          });
        })
        .then(readAnswer)
        .then(function (outcome) {
          if (sessionEnded(outcome.result)) {
            return null;
          }
          if (outcome.status !== 200) {
            throw fixedError(cameraReason(outcome.result, outcome.status));
          }
          const path = outcome.body.stream_path;
          if (typeof path !== "string" || !CAMERA_STREAM_PATTERN.test(path)) {
            throw fixedError("The PC answered an unexpected camera address");
          }
          // The tab was left, or the page hidden, while the passkey was checked: the pass is
          // never used, and it expires on the PC.
          if (shownPanel !== "live" || document.visibilityState !== "visible") {
            throw fixedError("Camera view stopped");
          }
          return openCameraStream(path, lasts);
        })
        .catch(function (error) {
          setText(cameraFeedback, failureText(error, PASSKEY_ERROR_TEXTS, "Camera view cancelled"));
          fetchCamera();
        });
    }
  );
}

// --- find my PC (GitHub #678)

const RING_PATH = "/api/ring";
const RING_OPTIONS_PATH = "/api/auth/ring/options";
const RING_START_PATH = "/api/ring/start";
const RING_STOP_PATH = "/api/ring/stop";
const RING_POLL_MS = 1000;
// A busy PC refuses one request now and then; after this many in a row nothing is known any more.
const MISSES_MAX = 3;
const UNREADABLE_TEXT = "It cannot be read now";
let ringMisses = 0;
let intruderMisses = 0;
// The output word of the PC picks one of two fixed sentences; anything else gets the third.
const RING_OUTPUT_TEXTS = {
  internal_speaker: "Ringing on the PC speakers",
  default_output: "Ringing on the current output",
};
const RING_OUTPUT_UNKNOWN_TEXT = "Ringing";
const RING_DISABLED_TEXT = "Find my PC is off on the PC (ring in remote.toml)";
const RING_RESTORE_FAILED_TEXT =
  "The ring stopped, but the previous volume could not be restored yet: the next ring retries it";
const RING_GENERIC_TEXT = "The ring was refused";
// Fixed English text by result code; an unknown code never shows its raw value.
const RING_REASONS = {
  audio_unavailable: "The PC has no usable audio output right now",
  restore_pending: "The PC could not restore its previous volume yet, so it will not ring again until it can",
  already_ringing: "The PC is already ringing",
  ring_busy: "The PC is busy with the previous ring, try again in a moment",
  ring_disabled: RING_DISABLED_TEXT,
  ring_failed: "The ring could not start on the PC; its previous volume is back",
  ring_aborted: "The ring was stopped while starting",
  invalid_volume: "The volume is out of range",
  invalid_duration: "The duration is out of range",
  no_session: "There is no session on the PC to ring",
  unavailable: "logind is unavailable",
  rate_limited: "Please wait a moment before trying again",
  passkey_rejected: "The passkey check was refused",
  forbidden: "Request refused",
};
let ringTimer = null;
let ringView = null;

function ringReason(result) {
  return labelOf(RING_REASONS, result, RING_GENERIC_TEXT);
}

function ringSelectedVolume() {
  return Number.parseInt(ringVolume.value, 10);
}

function ringSelectedDuration() {
  const chosen = Array.from(ringDurations).find(function (button) {
    return button.getAttribute("aria-pressed") === "true";
  });
  return Number.parseInt(chosen.value, 10);
}

// One word of the PC picks one fixed sentence; the seconds left have their own node, so a
// screen reader hears the start and the end and not each second.
function ringState(view) {
  if (view.state === "ringing") {
    return labelOf(RING_OUTPUT_TEXTS, view.output, RING_OUTPUT_UNKNOWN_TEXT);
  }
  if (view.state === "starting") {
    return "Starting the ring…";
  }
  return view.state === "stopping" ? "Stopping the ring…" : " ";
}

// The intruder alarm uses the same speaker: then the ring is not ours to stop from here.
function alarmRings() {
  return (
    intruderView !== null &&
    intruderView.armed === true &&
    (intruderView.state === "triggered" || intruderView.state === "ringing")
  );
}

function renderRing(view) {
  ringView = view;
  const known = answering && view !== null;
  const off = known && view.enabled !== true;
  const busy = known && !off && view.state !== "idle";
  const siren = known && !off && alarmRings();
  const ours = busy && !siren;
  const left = ours && Number.isInteger(view.remaining_s) ? ", " + view.remaining_s + " s left" : "";
  ringSection.querySelector(".off-here").hidden = !off;
  ringSection.querySelector(".fold-on").hidden = off;
  ringLine.classList.toggle("is-hot", busy);
  if (off) {
    setText(ringLine, OFF_SHORT_TEXT);
  } else if (siren) {
    setText(ringLine, "The intruder alarm is ringing");
  } else if (ours) {
    setText(ringLine, view.state === "ringing" ? "Ringing" + left : ringState(view));
  } else if (answering && ringMisses >= MISSES_MAX) {
    setText(ringLine, UNREADABLE_TEXT);
  } else {
    setText(ringLine, "It rings at the volume you choose");
  }
  setText(ringOutputNode, ours ? ringState(view) : " ");
  setText(ringLeftNode, left);
  ringStateNode.classList.toggle("is-empty", !ours);
  ringReach.dataset.ringing = String(ours && view.state === "ringing");
  ringVolume.disabled = busy;
  ringDurations.forEach(function (button) {
    button.disabled = busy;
  });
  ringStartButton.hidden = ours;
  ringStartButton.disabled = siren || view === null || passkeyRefusal() !== null || running.has("ring");
  ringStopButton.hidden = !ours;
  offReason(ringFeedback, off || ours ? null : siren ? RING_REASONS.already_ringing : passkeyRefusal());
  // Poll only while a ring runs or changes state; once idle, a new ring can start at once.
  if (busy && document.visibilityState === "visible") {
    startRingPolling();
  } else {
    stopRingPolling();
  }
  scene.refresh();
}

function startRingPolling() {
  if (ringTimer === null) {
    ringTimer = setInterval(fetchRing, RING_POLL_MS);
  }
}

function stopRingPolling() {
  if (ringTimer !== null) {
    clearInterval(ringTimer);
    ringTimer = null;
  }
}

function fetchRing() {
  return getJson(RING_PATH, fetchRing)
    .then(function (view) {
      if (signedOut) {
        return;
      }
      ringMisses = 0;
      const rang = ringView !== null && ringView.state === "ringing" && !alarmRings();
      renderRing(view);
      if (rang && view.state === "idle") {
        say("The ring stopped");
      }
    })
    .catch(function () {
      ringMisses += 1;
      if (ringMisses >= MISSES_MAX && !signedOut) {
        renderRing(null);
      }
    });
}

function durationWords(seconds) {
  return seconds < 60 ? seconds + " seconds" : seconds === 60 ? "1 minute" : seconds / 60 + " minutes";
}

function requestRing() {
  if (!browserCapabilities().webauthn) {
    setText(ringFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(ringFeedback, " ");
  const volume = ringSelectedVolume();
  const duration = ringSelectedDuration();
  askFirst(
    {
      title: "Ring the PC now?",
      text: "It plays a loud alarm at " + volume + " % for " + durationWords(duration) + ".",
      button: "Ring with my passkey",
      purpose: "ring",
    },
    function () {
      return postJson(RING_OPTIONS_PATH, "ring-options")
        .then(function (options) {
          if (options.status !== 200) {
            throw fixedError(ringReason(options.result));
          }
          return getAssertion(options.body, true);
        })
        .then(function (credential) {
          return postJson(RING_START_PATH, "ring-start", {
            volume_percent: volume,
            duration_s: duration,
            assertion: assertionBody(credential),
          });
        })
        .then(function (outcome) {
          if (!sessionEnded(outcome.result) && outcome.status !== 200) {
            throw fixedError(ringReason(outcome.result));
          }
        })
        .catch(function (error) {
          setText(ringFeedback, failureText(error, PASSKEY_ERROR_TEXTS, RING_GENERIC_TEXT));
        })
        .finally(function () {
          renderRing(ringView);
          fetchRing();
        });
    }
  );
}

function stopRing() {
  ringStopButton.disabled = true;
  setText(ringFeedback, " ");
  postJson(RING_STOP_PATH, "ring-stop")
    .then(function (outcome) {
      if (outcome.status !== 200) {
        if (!sessionEnded(outcome.result)) {
          setText(ringFeedback, ringReason(outcome.result));
        }
      } else if (outcome.body.restored === false) {
        setText(ringFeedback, RING_RESTORE_FAILED_TEXT);
      }
    })
    .catch(function () {
      setText(ringFeedback, RING_GENERIC_TEXT);
    })
    .finally(function () {
      ringStopButton.disabled = false;
      fetchRing();
    });
}

function ringVolumeChanged() {
  const volume = String(ringSelectedVolume());
  setText(ringVolumeValue, volume);
  ringVolume.setAttribute("aria-valuetext", volume + " %");
  ringReach.dataset.volume = volume;
  scene.refresh();
}

function ringDurationChosen(event) {
  ringDurations.forEach(function (button) {
    button.setAttribute("aria-pressed", String(button === event.currentTarget));
  });
}

// --- intruder alarm (GitHub #743)

const INTRUDER_PATH = "/api/intruder-alarm";
const INTRUDER_ARM_PATH = "/api/intruder-alarm/arm";
const INTRUDER_DISARM_OPTIONS_PATH = "/api/auth/intruder-alarm/disarm/options";
const INTRUDER_DISARM_PATH = "/api/intruder-alarm/disarm";
const INTRUDER_THRESHOLD_OPTIONS_PATH = "/api/auth/intruder-alarm/threshold/options";
const INTRUDER_THRESHOLD_PATH = "/api/intruder-alarm/threshold";
const INTRUDER_MIN_THRESHOLD = 1;
const INTRUDER_MAX_THRESHOLD = 10;
const INTRUDER_MAX_REMAINING_S = 30;
const INTRUDER_NOT_WATCHING_TEXT = "Armed, but it cannot ring now";
const INTRUDER_FLASHING_TEXT =
  "The sound is over. The lock screen flashes until you disarm the alarm or unlock the PC.";
const INTRUDER_UNREADABLE_TEXT = "The saved setting could not be read. The alarm is treated as off.";
const INTRUDER_OFF_HINT = "It rings for 30 seconds. A closed lid or a switched-off PC cannot ring.";
const INTRUDER_ARMED_HINT = "Disarming stops the alarm. It never unlocks the PC.";
const INTRUDER_REFUSED_TEXT = "The request was refused";
const INTRUDER_RESTORE_FAILED_TEXT =
  "Disarmed. The alarm stopped, but the previous volume could not be restored yet.";
// Fixed English text by status reason; an unknown reason shows no reason line.
const INTRUDER_REASONS = {
  kill_switch:
    "soos is turned off on the PC (/etc/soos/disabled); the alarm stays silent until it is turned back on.",
  ring_unavailable: "The PC cannot play sound right now.",
  alerts_unavailable: "Failed-password alerts are not working on the PC.",
  alerts_starting: "The PC is still reading its journal.",
  lock_screen_not_monitored: "The lock screen is not monitored (lock_screen_programs in remote.toml).",
  lock_state_not_reported:
    "The lock screen does not tell the system it is locked, so its passwords are not counted.",
  engine_failed: "The alarm stopped working on the PC; restart soos-remote.",
};
// Fixed English text by arm or disarm result; an unknown result never shows its raw value.
const INTRUDER_RESULTS = {
  armed: "Armed.",
  already_armed: "Already armed.",
  disarmed: "Disarmed.",
  already_disarmed: "Already off.",
  state_not_saved: "The PC could not save the setting; nothing changed.",
  unavailable: "The alarm is not available on the PC right now; nothing changed, try again.",
  intruder_alarm_disabled: "The intruder alarm is off on the PC (intruder_alarm in remote.toml).",
};
const INTRUDER_STOP_RESULTS = {
  stopped: "The alarm stopped. It stays armed.",
  not_ringing: "The alarm is not ringing.",
};
// The phone-set threshold (GitHub #839).
const INTRUDER_THRESHOLD_RESULTS = {
  threshold_out_of_range: "Choose a number from 1 to 10.",
};
let intruderView = null;
let intruderTimer = null;
// The number the PC reports, the number shown, and a save in flight: a refresh never erases a
// number that was changed here and not saved yet.
let intruderThresholdValue = null;
let intruderThresholdChosen = null;
let intruderThresholdBusy = false;

function hasKey(table, key) {
  return typeof key === "string" && Object.prototype.hasOwnProperty.call(table, key);
}

// An integer of the status inside [min, max], else null (the clause is dropped).
function boundedInteger(value, min, max) {
  return Number.isInteger(value) && value >= min && value <= max ? value : null;
}

function wrongPasswords(count) {
  return plural(count, "wrong password");
}

// The closed line of the row: [text, class].
function intruderLine(view, armed) {
  if (!armed) {
    return ["Off", null];
  }
  if (view.state === "triggered") {
    return ["Starting", "is-hot"];
  }
  if (view.state === "ringing") {
    const left = boundedInteger(view.remaining_s, 0, INTRUDER_MAX_REMAINING_S);
    return [left === null ? "Ringing" : "Ringing, " + left + " s left", "is-hot"];
  }
  if (view.state === "flashing") {
    return ["It went off, the screen flashes", "is-hot"];
  }
  return view.watching === true ? ["Armed", "is-good"] : [INTRUDER_NOT_WATCHING_TEXT, "is-bad"];
}

function renderIntruder(view) {
  intruderView = view;
  const known = answering && view !== null;
  const off = known && view.enabled !== true;
  const armed = known && !off && view.armed === true;
  const active = armed && (view.state === "triggered" || view.state === "ringing");
  // The siren ended but the lock screen keeps flashing (spec §2b.5): no siren to stop.
  const flashing = armed && view.state === "flashing";
  let line = [answering || latest === null ? STATE_LINES.unknown : "Not known while the PC does not answer", null];
  if (answering && intruderMisses >= MISSES_MAX) {
    line = [UNREADABLE_TEXT, null];
  }
  if (off) {
    line = [OFF_SHORT_TEXT, null];
  } else if (known) {
    line = intruderLine(view, armed);
  }
  setText(intruderStateNode, line[0]);
  ["is-hot", "is-good", "is-bad"].forEach(function (name) {
    intruderStateNode.classList.toggle(name, name === line[1]);
  });
  intruderSection.querySelector(".off-here").hidden = !off;
  intruderSection.querySelector(".fold-on").hidden = off;

  let reason = null;
  if (known && view.state_file === "unreadable") {
    reason = INTRUDER_UNREADABLE_TEXT;
  } else if (armed && hasKey(INTRUDER_REASONS, view.reason)) {
    reason = INTRUDER_REASONS[view.reason];
  }
  setText(intruderReasonNode, reason === null ? " " : reason);
  intruderReasonNode.hidden = reason === null;

  const threshold = known ? boundedInteger(view.threshold, INTRUDER_MIN_THRESHOLD, INTRUDER_MAX_THRESHOLD) : null;
  let banner = " ";
  if (active) {
    banner =
      (threshold === null ? "" : "Someone typed " + wrongPasswords(threshold) + " on the lock screen. ") +
      "The PC rings at full volume.";
  } else if (flashing) {
    banner = INTRUDER_FLASHING_TEXT;
  }
  setText(intruderBanner, banner);
  intruderStopButton.hidden = !active;

  const count = armed ? boundedInteger(view.count, 1, INTRUDER_MAX_THRESHOLD) : null;
  setText(intruderCountNode, count === null ? " " : "Wrong passwords so far: " + count);
  intruderCountNode.hidden = count === null;
  setText(intruderHint, armed ? INTRUDER_ARMED_HINT : INTRUDER_OFF_HINT);
  intruderArmButton.hidden = armed;
  intruderArmButton.disabled = !known;
  intruderDisarmButton.hidden = !armed;
  intruderDisarmButton.disabled = passkeyRefusal() !== null || running.has("intruderDisarm");
  offReason(intruderFeedback, off ? null : passkeyRefusal());
  if (intruderThresholdValue !== threshold) {
    // The PC reports another number: a choice made here and not saved stays.
    if (intruderThresholdChosen === intruderThresholdValue) {
      intruderThresholdChosen = threshold;
    }
    intruderThresholdValue = threshold;
  }
  renderIntruderThreshold();
  const marked = active || flashing;
  tabsNode.querySelector("[data-tab=protect] .mark").hidden = !marked;
  renderAnswer(attemptsToSee(), unseenText());
  if (ringView !== null) {
    renderRing(ringView);
  }
  // Poll only while the alarm fires, rings or flashes, and only while the page is visible.
  if (marked && document.visibilityState === "visible") {
    startIntruderPolling();
  } else {
    stopIntruderPolling();
  }
}

// "Save" appears only for a number that differs from the one of the PC.
function renderIntruderThreshold() {
  const chosen = intruderThresholdChosen;
  const fixed = intruderThresholdValue === null || intruderThresholdBusy || passkeyRefusal() !== null;
  setText(intruderThresholdNode, chosen === null ? "?" : String(chosen));
  intruderLessButton.disabled = fixed || chosen <= INTRUDER_MIN_THRESHOLD;
  intruderMoreButton.disabled = fixed || chosen >= INTRUDER_MAX_THRESHOLD;
  intruderThresholdSave.hidden = chosen === null || intruderThresholdValue === null || chosen === intruderThresholdValue;
  intruderThresholdSave.disabled = fixed;
  setText(intruderThresholdSave, chosen === null ? " " : "Save " + wrongPasswords(chosen));
}

function stepIntruderThreshold(by) {
  const next = boundedInteger(intruderThresholdChosen + by, INTRUDER_MIN_THRESHOLD, INTRUDER_MAX_THRESHOLD);
  if (next !== null) {
    intruderThresholdChosen = next;
    renderIntruderThreshold();
  }
}

function startIntruderPolling() {
  if (intruderTimer === null) {
    intruderTimer = setInterval(fetchIntruder, RING_POLL_MS);
  }
}

function stopIntruderPolling() {
  if (intruderTimer !== null) {
    clearInterval(intruderTimer);
    intruderTimer = null;
  }
}

function fetchIntruder() {
  return getJson(INTRUDER_PATH, fetchIntruder)
    .then(function (view) {
      intruderMisses = 0;
      if (!signedOut) {
        renderIntruder(view);
      }
    })
    .catch(function () {
      intruderMisses += 1;
      if (intruderMisses >= MISSES_MAX && !signedOut) {
        renderIntruder(null);
      }
    });
}

// The fixed text of a refusal, or of an answer that says nothing changed.
function intruderResultText(outcome) {
  if (hasKey(INTRUDER_RESULTS, outcome.result)) {
    return INTRUDER_RESULTS[outcome.result];
  }
  if (hasKey(INTRUDER_THRESHOLD_RESULTS, outcome.result)) {
    return INTRUDER_THRESHOLD_RESULTS[outcome.result];
  }
  return reasonFor(outcome.result, {}, INTRUDER_REFUSED_TEXT);
}

function armIntruder() {
  intruderArmButton.disabled = true;
  setText(intruderFeedback, " ");
  postJson(INTRUDER_ARM_PATH, "intruder-arm")
    .then(function (outcome) {
      if (sessionEnded(outcome.result)) {
        return;
      }
      if (outcome.status === 200 && intruderThresholdValue !== null) {
        say("Armed: " + wrongPasswords(intruderThresholdValue));
      } else {
        setText(intruderFeedback, intruderResultText(outcome));
      }
    })
    .catch(function () {
      setText(intruderFeedback, INTRUDER_REFUSED_TEXT);
    })
    .finally(function () {
      renderIntruder(intruderView);
      fetchIntruder();
    });
}

// A fresh user-verified passkey check every time; a failed disarm is never retried on its own
// (a retry needs a new assertion).
function disarmIntruder() {
  if (!browserCapabilities().webauthn) {
    setText(intruderFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(intruderFeedback, " ");
  const stays = answering && latest.state === "locked" ? " It stays locked." : "";
  askFirst(
    {
      title: "Disarm the alarm?",
      text: "The PC no longer rings after wrong passwords." + stays,
      button: "Disarm with my passkey",
      purpose: "intruderDisarm",
    },
    function () {
      return postJson(INTRUDER_DISARM_OPTIONS_PATH, "intruder-disarm-options")
        .then(function (options) {
          if (options.status !== 200) {
            throw fixedError(intruderResultText(options));
          }
          return getAssertion(options.body, true);
        })
        .then(function (credential) {
          return postJson(INTRUDER_DISARM_PATH, "intruder-disarm", {
            assertion: assertionBody(credential),
          });
        })
        .then(function (outcome) {
          if (sessionEnded(outcome.result)) {
            return;
          }
          if (outcome.status !== 200) {
            throw fixedError(intruderResultText(outcome));
          }
          if (outcome.body.stopped === true && outcome.body.restored === false) {
            setText(intruderFeedback, INTRUDER_RESTORE_FAILED_TEXT);
          } else {
            say("The alarm is off");
          }
        })
        .catch(function (error) {
          setText(intruderFeedback, failureText(error, PASSKEY_ERROR_TEXTS, INTRUDER_REFUSED_TEXT));
        })
        .finally(function () {
          renderIntruder(intruderView);
          fetchIntruder();
        });
    }
  );
}

// The threshold change (GitHub #839): a fresh user-verified passkey check every time, like the
// disarm; the number stays as chosen until the PC accepts it.
function saveIntruderThreshold() {
  if (!browserCapabilities().webauthn) {
    setText(intruderFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  setText(intruderFeedback, " ");
  const threshold = intruderThresholdChosen;
  askFirst(
    {
      title: "Change the alarm?",
      text: "It will ring after " + wrongPasswords(threshold) + " on the lock screen.",
      button: "Save with my passkey",
      purpose: "intruderThreshold",
    },
    function () {
      intruderThresholdBusy = true;
      renderIntruderThreshold();
      return postJson(INTRUDER_THRESHOLD_OPTIONS_PATH, "intruder-threshold-options")
        .then(function (options) {
          if (options.status !== 200) {
            throw fixedError(intruderResultText(options));
          }
          return getAssertion(options.body, true);
        })
        .then(function (credential) {
          return postJson(INTRUDER_THRESHOLD_PATH, "intruder-threshold", {
            threshold: threshold,
            assertion: assertionBody(credential),
          });
        })
        .then(function (outcome) {
          if (sessionEnded(outcome.result)) {
            return;
          }
          const saved = boundedInteger(outcome.body.threshold, INTRUDER_MIN_THRESHOLD, INTRUDER_MAX_THRESHOLD);
          if (outcome.status !== 200 || saved === null) {
            throw fixedError(intruderResultText(outcome));
          }
          intruderThresholdValue = saved;
          intruderThresholdChosen = saved;
          say("It rings after " + wrongPasswords(saved));
        })
        .catch(function (error) {
          setText(intruderFeedback, failureText(error, PASSKEY_ERROR_TEXTS, INTRUDER_REFUSED_TEXT));
        })
        .finally(function () {
          intruderThresholdBusy = false;
          renderIntruderThreshold();
          fetchIntruder();
        });
    }
  );
}

// Stopping a ringing alarm needs no passkey and goes through the ring stop; it stays armed.
function stopIntruderRing() {
  intruderStopButton.disabled = true;
  setText(intruderFeedback, " ");
  postJson(RING_STOP_PATH, "ring-stop")
    .then(function (outcome) {
      if (outcome.status !== 200) {
        if (!sessionEnded(outcome.result)) {
          setText(intruderFeedback, ringReason(outcome.result));
        }
      } else if (outcome.body.restored === false) {
        setText(intruderFeedback, RING_RESTORE_FAILED_TEXT);
      } else if (outcome.result === "stopped") {
        say("The sound stopped. Still armed");
      } else {
        setText(
          intruderFeedback,
          hasKey(INTRUDER_STOP_RESULTS, outcome.result) ? INTRUDER_STOP_RESULTS[outcome.result] : INTRUDER_REFUSED_TEXT
        );
      }
    })
    .catch(function () {
      setText(intruderFeedback, INTRUDER_REFUSED_TEXT);
    })
    .finally(function () {
      intruderStopButton.disabled = false;
      fetchIntruder();
      fetchRing();
    });
}

// --- feature tour (ADR 2026-10-17, GitHub #414; four pages, GitHub #921)

// The tour reads no data of the PC, makes no request and switches nothing.
const TOUR_STEPS = [
  {
    state: "locked",
    title: "Your PC, in your pocket",
    text: "See if it is locked, and lock it with one tap. This guide changes no setting.",
  },
  {
    state: "unlocked",
    title: "Unlock it from anywhere",
    text: "Your passkey is asked every time. With a security key or lost mode on, the phone cannot unlock.",
  },
  {
    state: "unlocked",
    title: "Find it, protect it",
    text: "Make it ring, ask where it is, arm the alarm, or turn on lost mode.",
  },
  {
    state: "locked",
    title: "You decide",
    text: "A message when someone tries a password. Each function can be turned off on the PC, in Settings, Phone.",
  },
];
// The second page on a PC that the Internet cannot reach.
const TOUR_UNLOCK_NEAR_TITLE = "Unlock it from your phone";

// soos-tour-storage:begin
// The only storage of the page (ADR 2026-10-17): one key whose only value is a fixed word, "the tour
// was closed once". Every access sits in the one try block: a blocked storage reads as "not seen".
const TOUR_STORAGE_KEY = "soos-remote-tour-v1";
const TOUR_STORAGE_SEEN = "seen";

// With markSeen === true, remembers the closed tour; otherwise answers whether it was.
function tourStorage(markSeen) {
  try {
    if (markSeen === true) {
      window.localStorage.setItem(TOUR_STORAGE_KEY, TOUR_STORAGE_SEEN);
      return true;
    }
    return window.localStorage.getItem(TOUR_STORAGE_KEY) === TOUR_STORAGE_SEEN;
  } catch (_) {
    return false;
  }
}
// soos-tour-storage:end

const tourSheet = document.querySelector("dialog.tour");
const tourTitle = tourSheet.querySelector("h2");
const tourText = tourSheet.querySelector(".tour-text");
const tourStep = tourSheet.querySelector(".tour-step");
const tourDots = tourSheet.querySelectorAll(".tour-dots i");
const tourMonitor = tourSheet.querySelector(".monitor");
const tourNextButton = tourSheet.querySelector(".tour-next");
const tourSkipButton = tourSheet.querySelector(".tour-skip");
let tourIndex = 0;
// True once the first-run tour was offered in this page lifetime.
let tourOffered = false;

function renderTour() {
  const step = TOUR_STEPS[tourIndex];
  const last = tourIndex === TOUR_STEPS.length - 1;
  const near = tourIndex === 1 && access.mode !== "funnel";
  setText(tourTitle, near ? TOUR_UNLOCK_NEAR_TITLE : step.title);
  setText(tourText, step.text);
  setText(tourStep, "Page " + (tourIndex + 1) + " of " + TOUR_STEPS.length);
  tourMonitor.dataset.state = step.state;
  tourDots.forEach(function (dot, index) {
    dot.classList.toggle("is-on", index === tourIndex);
  });
  setText(tourNextButton, last ? "Start" : "Next");
  setText(tourSkipButton, last ? "Close" : "Skip");
  scene.refresh();
}

function openTour() {
  tourIndex = 0;
  renderTour();
  openSheet(tourSheet);
  tourTitle.focus();
}

// Skip, Start, Escape, the back gesture or a tap outside: the closed tour is remembered.
function closeTour() {
  closeSheet(tourSheet);
  tourStorage(true);
}

function tourNext() {
  if (tourIndex === TOUR_STEPS.length - 1) {
    closeTour();
    return;
  }
  tourIndex += 1;
  renderTour();
  tourTitle.focus();
}

// The first-run tour: once per page lifetime, when this browser does not remember it, and
// after the start-up.
function offerTour() {
  if (tourOffered) {
    return;
  }
  tourOffered = true;
  scene.afterCurtain(function () {
    if (signedOut || questionSheet.open) {
      return;
    }
    if (!tourStorage()) {
      openTour();
    }
  });
}

// --- the guide, and what the two reading sheets share

const guideSheet = document.querySelector("dialog.guide");

function openSheet(sheet) {
  if (!sheet.open) {
    sheet.showModal();
    scene.sheetIn(sheet);
  }
}

function closeSheet(sheet) {
  if (sheet.open) {
    scene.sheetOut(sheet, function () {
      sheet.close();
    });
  }
}

// Escape, the back gesture and a tap outside leave through `close`.
function leaveSheetWith(sheet, close) {
  sheet.addEventListener("cancel", function (event) {
    event.preventDefault();
    close();
  });
  sheet.addEventListener("click", function (event) {
    if (event.target === sheet) {
      close();
    }
  });
}

function closeGuide() {
  closeSheet(guideSheet);
}

// "Show it" of a guide row, or a row that leads elsewhere.
function showFrom(event) {
  const name = event.currentTarget.dataset.show;
  if (guideSheet.open) {
    guideSheet.close();
  }
  showPlace(name);
}

// --- life cycle

function resume() {
  stopRetry();
  fetch(AUTH_STATE_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(function (state) {
      if (state.mode === "funnel" && state.authenticated !== true) {
        access = state;
        showLogin();
        return;
      }
      showApp(state);
      openStream();
      fetchStatus(true);
      fetchPush();
      fetchCamera();
      fetchRing();
      fetchIntruder();
      fetchPasskeys();
    })
    .catch(function () {
      // On the sign-in screen nothing is shown of the PC, so there is nothing to correct.
      if (!signedOut) {
        loseThePc();
      }
    });
}

lockButton.addEventListener("click", lockFrom(feedbackNode));
lockForView.addEventListener("click", lockFrom(cameraFeedback));
answerLockButton.addEventListener("click", lockFrom(alertsFeedback));
unlockButton.addEventListener("click", requestUnlock);
lostModeButton.addEventListener("click", requestLostMode);
// The sheet of the sign-in opens before the ceremony starts: the button's own listener is next.
loginButton.addEventListener("click", function () {
  if (!loginPending && browserCapabilities().webauthn) {
    waitForPasskey("login");
  }
});
loginButton.addEventListener("click", requestLogin);
loginBack.addEventListener("click", resume);
logoutButton.addEventListener("click", askLogout);
enrollCode.addEventListener("input", renderEnroll);
enrollButton.addEventListener("click", requestEnroll);
enrollBack.addEventListener("click", leaveEnroll);
enrollSignIn.addEventListener("click", leaveEnroll);
addPasskeyRow.addEventListener("click", openEnroll);
alertsAckButton.addEventListener("click", withSession(requestAlertsAck));
threadAllButton.addEventListener("click", function () {
  threadOpen = !threadOpen;
  renderThread();
  scene.refresh();
});
pushEnableButton.addEventListener("click", withSession(enableNotifications));
pushTestButton.addEventListener("click", withSession(sendTestNotification));
pushDisableButton.addEventListener("click", withSession(disableNotifications));
startButton.addEventListener("click", startCameraView);
cameraCanvas.addEventListener("click", toggleCameraFullscreen);
cameraCanvas.addEventListener("keydown", function (event) {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    toggleCameraFullscreen();
  }
});
cameraExpand.addEventListener("click", toggleCameraFullscreen);
cameraExit.addEventListener("click", function () {
  exitCameraFullscreen(true);
});
cameraTurn.addEventListener("click", toggleCameraOrientation);
[cameraStop, cameraHalt].forEach(function (button) {
  button.addEventListener("click", function () {
    stopCameraView(null);
    say("The view is over");
  });
});
ringStartButton.addEventListener("click", requestRing);
ringStopButton.addEventListener("click", withSession(stopRing));
ringVolume.addEventListener("input", ringVolumeChanged);
ringDurations.forEach(function (button) {
  button.addEventListener("click", ringDurationChosen);
});
intruderArmButton.addEventListener("click", withSession(armIntruder));
intruderDisarmButton.addEventListener("click", disarmIntruder);
intruderLessButton.addEventListener("click", function () {
  stepIntruderThreshold(-1);
});
intruderMoreButton.addEventListener("click", function () {
  stepIntruderThreshold(1);
});
intruderThresholdSave.addEventListener("click", saveIntruderThreshold);
intruderStopButton.addEventListener("click", withSession(stopIntruderRing));
retryButtons.forEach(function (button) {
  button.addEventListener("click", resume);
});
tabButtons.forEach(function (button) {
  button.addEventListener("click", function () {
    showTab(button.dataset.tab);
  });
});
document.querySelectorAll("section.fold").forEach(function (section) {
  section.querySelector(".row").addEventListener("click", function () {
    toggleFold(section, !section.classList.contains("is-open"));
  });
});
document.querySelectorAll("[data-show]").forEach(function (button) {
  button.addEventListener("click", showFrom);
});
document.querySelector(".tour-replay").addEventListener("click", openTour);
document.querySelector(".guide-open").addEventListener("click", function () {
  openSheet(guideSheet);
});
guideSheet.querySelector(".guide-close").addEventListener("click", closeGuide);
leaveSheetWith(guideSheet, closeGuide);
tourNextButton.addEventListener("click", tourNext);
tourSkipButton.addEventListener("click", closeTour);
leaveSheetWith(tourSheet, closeTour);
document.addEventListener("visibilitychange", function () {
  if (document.visibilityState === "visible") {
    resume();
  } else {
    closeQuestion();
    closeStream();
    stopRetry();
    stopRingPolling();
    stopIntruderPolling();
    stopCameraView("Camera view stopped (page hidden)");
  }
});
window.addEventListener("pagehide", function () {
  dropQuestion();
  stopCameraView(null);
  // The page may be kept by the browser: no position stays in it.
  showLocateBefore();
  setText(locateFeedback, " ");
});
document.addEventListener("fullscreenchange", cameraFullscreenChanged);
document.addEventListener("webkitfullscreenchange", cameraFullscreenChanged);
document.addEventListener("keydown", function (event) {
  if (event.key === "Escape" && cameraFull) {
    exitCameraFullscreen(true);
  }
});
applyCameraOrientation();
// No first-run tour on an #enroll= landing: it would cover the code (it is not marked as seen).
// No automatic passkey prompt either: that phone has no passkey yet.
if (readEnrollLanding()) {
  tourOffered = true;
  autoSignInOnLanding = false;
}
readFragment();
renderEnroll();
renderFunctions();
// A page given back by the browser's own cache asks again; a first load does it below.
window.addEventListener("pageshow", function (event) {
  if (event.persisted) {
    resume();
  }
});
setInterval(renderUpdated, TICK_MS);
registerServiceWorker();
watchNotificationTaps();
resume();
