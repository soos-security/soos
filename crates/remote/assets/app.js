/* soos remote companion page (GitHub #339, spec section 2.11; Funnel and passkey ADR
 * 2026-10-06, spec section 8).
 *
 * Server data only ever reaches the DOM through textContent. The page keeps no state
 * beyond the live EventSource: no script-readable cookie (the web session cookie is
 * HttpOnly), and no storage but one fixed flag remembering that the feature tour was closed
 * (the single tour storage block below). The only service worker (/sw.js) shows push notifications and,
 * when the browser renews a push subscription, re-sends it once to the PC. Staleness is measured with the browser's own
 * clock from the arrival of the last event, never by comparing checked_unix_ms with the
 * phone's clock.
 *
 * Find my PC (GitHub #678): a card of index.html; every ring needs a tap, a confirmation and a fresh passkey assertion, the status text is one of fixed sentences chosen by the output word, and nothing a device reports ever reaches the page.
 *
 * Passkeys: every WebAuthn ceremony is modal (a tap, then the passkey check:
 * Face ID, fingerprint or screen lock), always with user verification required, and never
 * names a credential: the server only answers with a challenge, so the phone offers the
 * passkey it holds for this site.
 *
 * Failed-password alerts (ADR 2026-10-06 "Failed-Password Alerts in soos-remote From the
 * System Journal"): the server only ever sends time, source class, account class, kind and
 * count, never the typed password. The page shows them with textContent, says "No failed
 * password attempts" only while the feature is active, and acknowledges exactly the view it
 * displayed (epoch and through headers; a stale view is re-fetched, never acknowledged).
 *
 * Push notifications (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts
 * Through a Separate Sender Unit"; Android ADR 2026-10-09): from the phone web app (the
 * iPhone home-screen app or a supporting browser), "Enable notifications" asks
 * the permission from the tap itself, subscribes with the PC's public VAPID key fetched
 * before the tap, and hands the subscription to the PC. A notification carries counts and
 * classes only, never the typed password.
 *
 * Live camera view (ADR 2026-10-07 "Live Camera View in soos-remote Through the Daemon
 * Preview Channel"): the card is built at runtime (no markup id). Every view needs a tap,
 * a confirmation and a fresh passkey assertion (Face ID, fingerprint or screen lock); the
 * multipart JPEG stream is read with fetch and a ReadableStream into a bounded buffer, each part decoded with
 * createImageBitmap and drawn on a canvas, then released. No image element, no object
 * address, no storage; the view stops when the page is hidden or left. A tap on the live
 * image toggles full screen (element fullscreen where the browser has it, a fixed overlay
 * otherwise, as on iPhone Safari); one button switches between two modes, landscape (the
 * image as captured) and portrait (the image turned by 90°), through a CSS class only. The
 * mode lives in memory for the page lifetime and is never stored. Every end
 * of a view leaves full screen. A new view may start right after the previous one ended
 * (owner request 2026-10-07), always after a fresh passkey assertion.
 *
 * Battery level (ADR 2026-10-07 "Live Battery Level in soos-remote"): level, charge state
 * and mains presence only, from event: battery on the status stream only, shown with
 * textContent; hidden while the PC is unreachable or the stream is down.
 *
 * Offline history (ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
 * soos-remote"): the PC lists when it was offline, as reason and times only, fetched from
 * /api/offline with the status and shown with textContent in the phone's own time zone; the
 * card is built at runtime (no markup id).
 *
 * Browser support (ADR 2026-10-13 "Browser Support Policy for the soos-remote Web App"):
 * one pure probe, browserCapabilities(), says from feature detection only (never the
 * User-Agent) what this browser can do; every passkey, push, service worker, stream and
 * image-decoding call sits behind it. A missing feature disables or hides only its own
 * control with a fixed explanation; lock and status keep working. The flags are hints for
 * the page only: every server check is the same for every browser. Messages are fixed
 * strings of this file; a browser's own error text is never shown.
 *
 * Feature tour (ADR 2026-10-17 "Phone Onboarding Tour in the soos-remote Web App and Its
 * Single Storage Exception"): a short tour opens once after sign-in, or on the first tailnet
 * visit, and again from Feature tour in the footer. It explains each feature of this page,
 * what it exposes and where to turn it off, with fixed text only; it reads no server data,
 * makes no request and switches nothing. The card is built at runtime (no markup id). The
 * browser remembers only that the tour was closed, through the one guarded helper of the
 * tour storage block; when site data is blocked the tour simply shows again.
 */
"use strict";

// Show "Unreachable" when no event arrived for this long (the server re-sends every 15 s).
const STALE_UI_MS = 45000;
// After a lock request, report "LockedHint unchanged" unless the stream confirmed "locked".
const LOCK_CONFIRM_UI_MS = 5000;
// After an unlock request, report "LockedHint unchanged" unless the stream confirmed
// "unlocked".
const UNLOCK_CONFIRM_UI_MS = 5000;
// Refresh the relative "Updated N s ago" and "idle for N min" lines at this cadence.
const TICK_MS = 1000;

// Button labels (the markup carries the same text for the no-script fallback).
const LOCK_LABEL = "Lock now";
const UNLOCK_LABEL = "Unlock now";
const LOST_MODE_LABEL = "Lost mode";
const PUSH_ENABLE_LABEL = "Enable notifications";
const PUSH_TEST_LABEL = "Send test notification";
const PUSH_DISABLE_LABEL = "Disable notifications";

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
// Rows shown in the offline history card (the PC keeps at most 32).
const OFFLINE_HISTORY_SHOWN = 10;
const OFFLINE_REASONS = {
  network_lost: "Network lost",
  wifi_disabled: "Wi-Fi turned off",
  sleep: "Sleep",
  shutdown_or_crash: "Shutdown or crash",
};
// History rows shown (the server keeps at most 32).
const ALERTS_HISTORY_SHOWN = 10;

const ALERT_SOURCES = {
  lock_screen: "lock screen",
  sudo: "sudo",
  login: "login",
  other: "other",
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

// Every passkey ceremony (login, enroll, unlock, camera view).
// The six WebAuthn transport names (anything else is dropped).
const PASSKEY_TRANSPORTS = ["internal", "hybrid", "usb", "nfc", "ble", "smart-card"];
// Most credentials named on the unlock and camera ceremonies (the server stores at most 4).
const MAX_NAMED_CREDENTIALS = 4;
// Most transport names sent with a registration (the server refuses more than 8).
const MAX_REGISTER_TRANSPORTS = 8;
const PASSKEY_PROMPT_TEXT = "Confirm with your passkey (Face ID, fingerprint or screen lock)…";
// The purpose of each passkey prompt, shown before the platform prompt, which names only the
// site (GitHub #478): soos never shows a QR code to scan, so a prompt for a code on another
// screen is not yours to approve.
const PASSKEY_PROMPTS = {
  login: "Sign in to soos. " + PASSKEY_PROMPT_TEXT,
  unlock: "Unlock the PC. " + PASSKEY_PROMPT_TEXT,
  cameraView: "Start the camera view. " + PASSKEY_PROMPT_TEXT,
  ring: "Ring the PC. " + PASSKEY_PROMPT_TEXT,
  lostMode: "Put the PC in lost mode. " + PASSKEY_PROMPT_TEXT,
  intruderDisarm: "Disarm the intruder alarm. " + PASSKEY_PROMPT_TEXT,
  intruderThreshold: "Change the intruder alarm threshold. " + PASSKEY_PROMPT_TEXT,
  enroll: "Add this device's passkey. " + PASSKEY_PROMPT_TEXT,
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
  "This browser cannot use passkeys, so sign-in, unlock, passkey enrollment and the camera view are off here; lock and status still work on the tailnet";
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
// A session that ends this soon after an automatic sign-in arms no new automatic attempt, so a
// session refused right after it is opened can never chain prompts (GitHub #893, never a loop).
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
};
// Enrollment adds the error of a passkey that already exists (create() only).
const ENROLL_ERROR_TEXTS = Object.assign({}, PASSKEY_ERROR_TEXTS, {
  InvalidStateError: PASSKEY_REASONS.already_registered,
});

const stateNode = document.getElementById("state");
const activityNode = document.getElementById("activity");
const updatedNode = document.getElementById("updated");
const feedbackNode = document.getElementById("feedback");
const lockButton = document.getElementById("lock");
const unlockButton = document.getElementById("unlock");
const lostModeButton = document.getElementById("lost-mode");
const statusCard = document.getElementById("status-card");
const statTile = statusCard.querySelector(".stat-tile");
const loginSection = document.getElementById("login");
const loginButton = document.getElementById("login-button");
const loginFeedback = document.getElementById("login-feedback");
const logoutButton = document.getElementById("logout");
const enrollSection = document.getElementById("enroll");
const enrollCode = document.getElementById("enroll-code");
const enrollButton = document.getElementById("enroll-button");
const enrollFeedback = document.getElementById("enroll-feedback");
const pairingSection = document.querySelector("section.pairing");
const openInAppLink = pairingSection.querySelector("a.open-in-app");
const pairingFunnelNote = pairingSection.querySelector("p.pairing-funnel");
const pairingHint = loginSection.querySelector("p.pairing-hint");
const alertsSection = document.getElementById("alerts");
const alertsSummary = document.getElementById("alerts-summary");
const alertsCoverage = document.getElementById("alerts-coverage");
const alertsHistory = document.getElementById("alerts-history");
const alertsAckButton = document.getElementById("alerts-ack");
const alertsFeedback = document.getElementById("alerts-feedback");
const pushSection = document.getElementById("push");
const pushStateNode = document.getElementById("push-state");
const pushDevices = document.getElementById("push-devices");
const pushHint = document.getElementById("push-hint");
const pushEnableButton = document.getElementById("push-enable");
const pushTestButton = document.getElementById("push-test");
const pushDisableButton = document.getElementById("push-disable");
const pushFeedback = document.getElementById("push-feedback");
// The Find my PC card is markup without ids (the element ids of the page are pinned): it is
// found by its classes.
const ringSection = document.querySelector("section.ring");
const ringStateNode = ringSection.querySelector(".ring-state");
const ringVolume = ringSection.querySelector(".ring-volume");
const ringVolumeValue = ringSection.querySelector(".ring-volume-value");
const ringDuration = ringSection.querySelector(".ring-duration");
const ringStartButton = ringSection.querySelector(".ring-start");
const ringStopButton = ringSection.querySelector(".ring-stop");
const ringFeedback = ringSection.querySelector(".ring-feedback");
// The intruder alarm card (GitHub #743): class-only hooks, no element id.
const intruderSection = document.querySelector("section.intruder");
const intruderStateNode = intruderSection.querySelector(".intruder-state");
const intruderReasonNode = intruderSection.querySelector(".intruder-reason");
const intruderBanner = intruderSection.querySelector(".intruder-banner");
const intruderArmButton = intruderSection.querySelector(".intruder-arm");
const intruderDisarmButton = intruderSection.querySelector(".intruder-disarm");
const intruderStopButton = intruderSection.querySelector(".intruder-stop");
const intruderFeedback = intruderSection.querySelector(".intruder-feedback");
const intruderThresholdSelect = intruderSection.querySelector(".intruder-threshold");
const intruderThresholdSave = intruderSection.querySelector(".intruder-threshold-save");

// The battery line, built at run time between the activity and the "Updated" lines.
const batteryNode = document.createElement("p");
batteryNode.className = "detail battery";
batteryNode.hidden = true;
updatedNode.parentNode.insertBefore(batteryNode, updatedNode);

// The "Offline history" card, built at run time before the push card (no markup id).
const offlineSection = document.createElement("section");
offlineSection.className = "card offline";
offlineSection.hidden = true;
offlineSection.setAttribute("aria-live", "polite");
const offlineTitle = document.createElement("h2");
const offlineSummary = document.createElement("p");
offlineSummary.className = "detail";
const offlineMonitor = document.createElement("p");
offlineMonitor.className = "banner banner-warn";
offlineMonitor.hidden = true;
const offlineHistory = document.createElement("ul");
offlineHistory.className = "offline-history table";
offlineSection.appendChild(offlineTitle);
offlineSection.appendChild(offlineSummary);
offlineSection.appendChild(offlineMonitor);
offlineSection.appendChild(offlineHistory);
pushSection.parentNode.insertBefore(offlineSection, pushSection);
setText(offlineTitle, "Offline history");

// The "Acknowledged in the last 24 hours" list, built at run time before the Acknowledge
// button (no markup id; GitHub #563).
const alertsAcknowledgedTitle = document.createElement("p");
alertsAcknowledgedTitle.className = "detail";
alertsAcknowledgedTitle.hidden = true;
const alertsAcknowledged = document.createElement("ul");
alertsAcknowledged.className = "alerts-history alerts-acknowledged table";
alertsAcknowledged.hidden = true;
alertsAckButton.parentNode.insertBefore(alertsAcknowledgedTitle, alertsAckButton);
alertsAckButton.parentNode.insertBefore(alertsAcknowledged, alertsAckButton);
setText(alertsAcknowledgedTitle, "Acknowledged in the last 24 hours");

let source = null;
let statusPoll = null;
let latest = null;
let lastEventAt = 0;
let lockRequestedAt = 0;
let lockConfirmTimer = null;
let unlockRequestedAt = 0;
let unlockConfirmTimer = null;
let signedOut = false;
// The automatic passkey prompt of the sign-in screen (GitHub #893): no screen shown yet, the
// first landing may prompt (not on an #enroll= landing), one attempt waits for a visible page,
// Sign out was chosen (until the next sign-in), the sign-in line to restore after a silent
// refusal, a sign-in ceremony (button or automatic) in flight, and when the last automatic
// sign-in succeeded.
let autoSignInFirstScreen = true;
let autoSignInOnLanding = true;
let autoSignInArmed = false;
let autoSignInSuppressed = false;
let autoSignInText = " ";
let loginPending = false;
let autoSignInAt = 0;
let alertsView = null;
let pushView = null;
let pushRegistration = null;
let batteryView = null;

function setText(node, text) {
  node.textContent = text;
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

// --- base64url <-> ArrayBuffer (no padding), written by hand -------------------------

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

// --- JSON requests --------------------------------------------------------------------

function postJson(path, action, body) {
  const headers = { "X-Soos-Action": action };
  const init = { method: "POST", headers: headers, cache: "no-store" };
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  return fetch(path, init).then(function (response) {
    return response
      .json()
      .catch(function () {
        return {};
      })
      .then(function (json) {
        return { status: response.status, body: json, result: json.result };
      });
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

// A modal passkey assertion over a server challenge. With `nameCredentials`, the
// credentials listed by the server (unlock, camera) are passed as the allow list so the
// phone goes straight to the biometric prompt; sign-in never names one.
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
  return navigator.credentials.get({ publicKey: publicKey });
}

// --- screens ------------------------------------------------------------------------

// The Sign out button and the feedback-line hook of the :has() fallback in style.css.
function setLogoutHidden(hidden) {
  logoutButton.hidden = hidden;
  feedbackNode.classList.toggle("feedback-last", hidden);
}

function showLogin(message) {
  // The sign-in screen shown again while signed out (a resume) keeps its line, and so does a
  // sign-in ceremony in flight.
  const keepLine = loginPending || (signedOut && message === undefined);
  armAutoSignIn(signedOut, message);
  signedOut = true;
  closeStream();
  clearBattery();
  latest = null;
  loginSection.hidden = false;
  statusCard.hidden = true;
  showLocateCard(false);
  setLogoutHidden(true);
  enrollSection.hidden = true;
  alertsSection.hidden = true;
  alertsView = null;
  offlineSection.hidden = true;
  clearChildren(offlineHistory);
  pushSection.hidden = true;
  pushView = null;
  stopCameraView(null);
  buildCameraCard().section.hidden = true;
  buildPasskeysCard().section.hidden = true;
  intruderSection.hidden = true;
  stopIntruderPolling();
  // A sign-in ceremony in flight keeps the button disabled and its prompt line.
  loginButton.disabled = loginPending || !browserCapabilities().webauthn;
  if (!keepLine) {
    setText(loginFeedback, loginButton.disabled ? PASSKEY_UNSUPPORTED_TEXT : message || " ");
  }
  // The feature tour never stays over the sign-in screen (it is not marked as seen).
  if (tour !== null) {
    tour.section.hidden = true;
  }
  runAutoSignIn();
}

function showApp(state) {
  signedOut = false;
  settleAutoSignIn();
  loginSection.hidden = true;
  statusCard.hidden = false;
  showLocateCard(true);
  setLogoutHidden(state.mode !== "funnel");
  // On the tailnet, Sign out is offered once a web session is held (GitHub #751).
  if (state.session === true) {
    setLogoutHidden(false);
  }
  enrollSection.hidden = !(state.mode === "tailnet" && state.enrollment === true);
  if (!browserCapabilities().webauthn) {
    enrollButton.disabled = true;
    setText(enrollFeedback, PASSKEY_UNSUPPORTED_TEXT);
    setText(feedbackNode, PASSKEY_UNSUPPORTED_TEXT);
  }
  offerTour();
}

function render(view, reachable) {
  const state = reachable ? view.state : "unreachable";
  const label = Object.prototype.hasOwnProperty.call(LABELS, state) ? LABELS[state] : LABELS.unknown;
  setText(stateNode, label);
  stateNode.dataset.state = state;
  stateNode.className = "state state-" + state.replace(/[^a-z_]/g, "");
  // Hook of the :has() fallback in style.css: known states only.
  statTile.dataset.state = Object.prototype.hasOwnProperty.call(LABELS, state) ? state : "unknown";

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
  } else if (!reachable) {
    setText(activityNode, "The PC is off, asleep, or unreachable");
  } else if (view.state === "no_session") {
    setText(activityNode, "No local desktop session for the owner");
  } else {
    setText(activityNode, "logind could not be read");
  }

  lockButton.disabled = !(reachable && view.state === "unlocked");
  unlockButton.disabled = !(reachable && view.state === "locked" && browserCapabilities().webauthn);
  // Lost mode only ever adds a restriction, so it is offered in every reachable state.
  lostModeButton.disabled = !(reachable && browserCapabilities().webauthn);
  if (reachable && view.state === "locked" && lockRequestedAt !== 0) {
    confirmLock();
  }
  if (reachable && view.state === "unlocked" && unlockRequestedAt !== 0) {
    confirmUnlock();
  }
  showBattery(reachable);
}

// --- battery level ------------------------------------------------------------------

// The battery line of a view, or null to hide it (unknown states fail closed).
function batteryText(view) {
  if (view === null || typeof view !== "object" || typeof view.state !== "string") {
    return null;
  }
  if (view.state === "unavailable") {
    return "Battery: unknown";
  }
  if (view.state === "no_battery") {
    return "No battery";
  }
  if (view.state !== "present") {
    return null;
  }
  const p = view.percent;
  const level = Number.isInteger(p) && p >= 0 && p <= 100 ? "Battery " + p + "%" : "Battery level unknown";
  let suffix = "";
  if (view.charge === "charging") {
    suffix = ", charging";
  } else if (view.charge === "discharging") {
    suffix = ", on battery";
  } else if (view.charge === "full") {
    suffix = ", full";
  } else if (view.charge === "not_charging") {
    suffix = ", plugged in, not charging";
  }
  if (suffix === "" && view.external_power === true) {
    suffix = ", plugged in";
  }
  return level + suffix;
}

function showBattery(reachable) {
  const text = reachable && !signedOut ? batteryText(batteryView) : null;
  batteryNode.hidden = text === null;
  setText(batteryNode, text === null ? " " : text);
}

function renderBattery(view) {
  batteryView = view;
  showBattery(true);
}

function clearBattery() {
  batteryView = null;
  showBattery(false);
}

function renderUpdated() {
  if (signedOut || latest === null || lastEventAt === 0) {
    setText(updatedNode, " ");
    return;
  }
  const seconds = Math.max(0, Math.round((Date.now() - lastEventAt) / 1000));
  setText(updatedNode, "Updated " + seconds + " s ago");
  if (Date.now() - lastEventAt > STALE_UI_MS) {
    render(latest, false);
  } else {
    render(latest, true);
  }
}

function accept(view) {
  latest = view;
  lastEventAt = Date.now();
  render(view, true);
  renderUpdated();
}

// Motion hook (Docs/UI_MOTION.md W2): the pending star shows while a lock or unlock request
// waits for its confirmation. It follows the two request flags and nothing else, so it lasts
// at most LOCK_CONFIRM_UI_MS / UNLOCK_CONFIRM_UI_MS; every write of a flag is followed by a call.
function syncPending() {
  lockButton.classList.toggle("is-pending", lockRequestedAt !== 0);
  unlockButton.classList.toggle("is-pending", unlockRequestedAt !== 0);
  statTile.classList.toggle("is-pending", lockRequestedAt !== 0 || unlockRequestedAt !== 0);
}

function confirmLock() {
  lockRequestedAt = 0;
  syncPending();
  if (lockConfirmTimer !== null) {
    clearTimeout(lockConfirmTimer);
    lockConfirmTimer = null;
  }
  setText(feedbackNode, "Locked");
}

function confirmUnlock() {
  unlockRequestedAt = 0;
  syncPending();
  if (unlockConfirmTimer !== null) {
    clearTimeout(unlockConfirmTimer);
    unlockConfirmTimer = null;
  }
  setText(feedbackNode, "Unlocked");
}

function openStream() {
  closeStream();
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
    // EventSource reconnects on its own; one fetch decides between a transient blip, an
    // expired web session and an unreachable PC. The battery line stays hidden until the
    // reopened stream sends its first battery frame.
    clearBattery();
    fetchStatus(true);
    // A refused stream (503 too_many_streams, 403) is closed for good and never reconnects:
    // the status is then polled at the server's keep-alive cadence until the next resume, so
    // the page never turns stale and Lock now stays usable.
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
  fetch(STATUS_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (response.status === 403) {
        return response.json().then(function (body) {
          if (body.result === "login_required") {
            showLogin("Your session ended, please sign in again");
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
      if (view !== null) {
        accept(view);
        fetchAlerts();
        fetchOffline();
      }
    })
    .catch(function () {
      if (markUnreachableOnFailure && !signedOut) {
        render(latest === null ? { state: "unreachable" } : latest, false);
      }
    });
}

// --- failed-password alerts -----------------------------------------------------------

function plural(count, word) {
  return count + " " + word + (count === 1 ? "" : "s");
}

function clockTime(unixMs) {
  if (typeof unixMs !== "number") {
    return "--:--";
  }
  return new Date(unixMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function labelOf(table, key) {
  return Object.prototype.hasOwnProperty.call(table, key) ? table[key] : "other";
}

function renderAlerts(view) {
  if (signedOut || view === null || typeof view !== "object") {
    return;
  }
  alertsView = view;
  if (view.state === "disabled") {
    alertsSection.hidden = true;
    return;
  }
  const firstShow = alertsSection.hidden;
  alertsSection.hidden = false;
  // Motion hook (Docs/UI_MOTION.md W6): the list staggers on its first render after the card
  // appears, never on a refresh.
  alertsHistory.classList.toggle("stagger-once", firstShow);
  const wrong = typeof view.unacknowledged_wrong_password === "number" ? view.unacknowledged_wrong_password : 0;
  const lockedOut = typeof view.unacknowledged_locked_out === "number" ? view.unacknowledged_locked_out : 0;
  const notMonitored = view.lock_screen === "not_configured";
  let counts = "";
  if (wrong > 0 || lockedOut > 0) {
    counts = plural(wrong, "failed password attempt");
    counts += ", last at " + clockTime(view.last_unix_ms);
    counts += " (" + labelOf(ALERT_SOURCES, view.last_source) + ")";
    if (lockedOut > 0) {
      counts += " and " + plural(lockedOut, "attempt") + " while locked out";
    }
  }
  let summary;
  if (view.state === "active") {
    if (counts !== "") {
      summary = counts;
    } else if (notMonitored) {
      summary = "No failed password attempts (sudo, login, other)";
    } else {
      summary = "No failed password attempts";
    }
  } else {
    if (view.state === "unavailable") {
      summary = "Password alerts unavailable";
      if (Object.prototype.hasOwnProperty.call(ALERT_REASONS, view.reason)) {
        summary += ": " + ALERT_REASONS[view.reason];
      }
    } else {
      summary = "Password alerts catching up with the system journal";
    }
    if (counts !== "") {
      summary += ". " + counts;
    }
  }
  setText(alertsSummary, summary);
  alertsSection.classList.toggle("alerts-attention", counts !== "");
  alertsCoverage.hidden = !notMonitored;
  setText(alertsCoverage, notMonitored ? "Lock screen not monitored — see setup" : " ");

  while (alertsHistory.firstChild) {
    alertsHistory.removeChild(alertsHistory.firstChild);
  }
  appendAlertItems(alertsHistory, view.history);
  // Acknowledged entries stay listed for 24 h (GitHub #563): an acknowledgement sent with a
  // stolen session cannot hide the attempts from the owner.
  while (alertsAcknowledged.firstChild) {
    alertsAcknowledged.removeChild(alertsAcknowledged.firstChild);
  }
  const acknowledgedShown = appendAlertItems(alertsAcknowledged, view.acknowledged);
  alertsAcknowledgedTitle.hidden = acknowledgedShown === 0;
  alertsAcknowledged.hidden = acknowledgedShown === 0;
  alertsAckButton.hidden = !(wrong > 0 || lockedOut > 0) || typeof view.epoch !== "string";
}

/** Appends one item per record (newest first) to the empty `list`; returns how many. */
function appendAlertItems(list, records) {
  const shown = Array.isArray(records) ? records.slice(0, ALERTS_HISTORY_SHOWN) : [];
  shown.forEach(function (record) {
    const item = document.createElement("li");
    const count = typeof record.count === "number" ? record.count : 0;
    const what =
      record.kind === "locked_out"
        ? plural(count, "attempt") + " while locked out"
        : plural(count, "wrong password");
    setText(
      item,
      clockTime(record.last_unix_ms) +
        " " +
        labelOf(ALERT_SOURCES, record.source) +
        ", " +
        labelOf(ALERT_ACCOUNTS, record.account) +
        ", " +
        what
    );
    list.appendChild(item);
  });
  return shown.length;
}

function fetchAlerts() {
  if (signedOut) {
    return;
  }
  fetch(ALERTS_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(renderAlerts)
    .catch(function () {
      // The status line already reports an unreachable PC.
    });
}

// --- offline history ------------------------------------------------------------------

function clearChildren(node) {
  while (node.firstChild) {
    node.removeChild(node.firstChild);
  }
}

function dateTime(unixMs) {
  if (typeof unixMs !== "number") {
    return "--";
  }
  return new Date(unixMs).toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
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

function renderOffline(view) {
  if (signedOut || view === null || typeof view !== "object") {
    return;
  }
  if (view.state === "disabled") {
    offlineSection.hidden = true;
    return;
  }
  offlineSection.hidden = false;
  clearChildren(offlineHistory);
  if (view.state !== "active") {
    setText(
      offlineSummary,
      view.reason === "store_failed"
        ? "Offline alerts unavailable: the history file on the PC was refused"
        : "Offline alerts unavailable"
    );
    offlineMonitor.hidden = true;
    setText(offlineMonitor, " ");
    return;
  }
  const rows = Array.isArray(view.intervals) ? view.intervals : [];
  setText(
    offlineSummary,
    rows.length === 0 ? "No offline period recorded" : plural(rows.length, "offline period") + " recorded"
  );
  const unmonitored = view.network_monitor === "unavailable";
  offlineMonitor.hidden = !unmonitored;
  setText(
    offlineMonitor,
    unmonitored
      ? "Network changes are not monitored on this PC (NetworkManager not found); sleep and shutdown are"
      : " "
  );
  rows.slice(0, OFFLINE_HISTORY_SHOWN).forEach(function (row) {
    const item = document.createElement("li");
    const reason = Object.prototype.hasOwnProperty.call(OFFLINE_REASONS, row.reason)
      ? OFFLINE_REASONS[row.reason]
      : "Other";
    setText(
      item,
      dateTime(row.start_unix_ms) +
        " \u2013 " +
        clockTime(row.end_unix_ms) +
        " \u00b7 " +
        durationText(row.duration_ms) +
        " \u00b7 " +
        reason
    );
    offlineHistory.appendChild(item);
  });
}

function fetchOffline() {
  if (signedOut) {
    return;
  }
  fetch(OFFLINE_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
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
  fetch(ALERTS_ACK_PATH, {
    method: "POST",
    cache: "no-store",
    headers: {
      "X-Soos-Action": "alerts-ack",
      "X-Soos-Alerts-Epoch": view.epoch,
      "X-Soos-Alerts-Through": String(view.through),
    },
  })
    .then(function (response) {
      return response
        .json()
        .catch(function () {
          return {};
        })
        .then(function (body) {
          return { status: response.status, body: body };
        });
    })
    .then(function (outcome) {
      if (outcome.status === 200) {
        setText(alertsFeedback, "Acknowledged");
        renderAlerts(outcome.body);
        return;
      }
      if (outcome.body.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return;
      }
      if (outcome.body.result === "stale_view") {
        // The PC restarted since this view: show the fresh one, never acknowledge it blindly.
        setText(alertsFeedback, "New attempts since this view, check them and acknowledge again");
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

// --- lock -----------------------------------------------------------------------------

function requestLock() {
  lockButton.disabled = true;
  setText(feedbackNode, "Lock requested…");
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
      setText(feedbackNode, "The desktop did not confirm the lock (LockedHint unchanged)");
      if (latest !== null) {
        render(latest, true);
      }
    }
  }, LOCK_CONFIRM_UI_MS);

  fetch(LOCK_PATH, { method: "POST", headers: { "X-Soos-Action": "lock" } })
    .then(function (response) {
      return response.json().then(function (body) {
        return { status: response.status, result: body.result };
      });
    })
    .then(function (outcome) {
      if (outcome.status === 202) {
        return;
      }
      lockRequestedAt = 0;
      syncPending();
      if (lockConfirmTimer !== null) {
        clearTimeout(lockConfirmTimer);
        lockConfirmTimer = null;
      }
      if (outcome.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return;
      }
      const reasons = {
        no_session: "No session to lock",
        already_locked: "Already locked (as reported by the desktop)",
        lock_disabled: "Remote lock is off on the PC (allow_lock = false in remote.toml)",
        lock_tailnet_only: "Remote lock is available on the tailnet only (allow_lock_funnel)",
        rate_limited: "Please wait a moment before locking again",
        unavailable: "logind is unavailable",
        forbidden: "Request refused",
      };
      setText(feedbackNode, reasonFor(outcome.result, reasons, "Lock refused (" + outcome.status + ")"));
      fetchStatus(false);
    })
    .catch(function () {
      lockRequestedAt = 0;
      syncPending();
      if (lockConfirmTimer !== null) {
        clearTimeout(lockConfirmTimer);
        lockConfirmTimer = null;
      }
      setText(feedbackNode, "Lock request failed");
      fetchStatus(true);
    });
}

// --- unlock (a fresh passkey assertion every time) -------------------------------------

function unlockFailed(status, result) {
  unlockRequestedAt = 0;
  syncPending();
  if (unlockConfirmTimer !== null) {
    clearTimeout(unlockConfirmTimer);
    unlockConfirmTimer = null;
  }
  if (result === "login_required") {
    showLogin("Your session ended, please sign in again");
    return;
  }
  const reasons = {
    no_session: "No session to unlock",
    already_unlocked: "Already unlocked",
    rate_limited: "Please wait a moment before unlocking again",
    unavailable: "logind is unavailable",
    unlock_disabled:
      "Remote unlock is off on the PC (allow_unlock in remote.toml, or the soos kill switch)",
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
  // A deliberate second tap, then the passkey check: a stray tap must never open the PC.
  if (!window.confirm("Unlock the PC now?")) {
    return;
  }
  unlockButton.disabled = true;
  setText(feedbackNode, PASSKEY_PROMPTS.unlock);

  postJson(UNLOCK_OPTIONS_PATH, "unlock-options")
    .then(function (options) {
      if (options.status !== 200) {
        unlockFailed(options.status, options.result);
        return null;
      }
      return getAssertion(options.body, true).then(function (credential) {
        setText(feedbackNode, "Unlock requested…");
        unlockRequestedAt = Date.now();
        syncPending();
        if (unlockConfirmTimer !== null) {
          clearTimeout(unlockConfirmTimer);
        }
        unlockConfirmTimer = setTimeout(function () {
          unlockConfirmTimer = null;
          if (unlockRequestedAt !== 0) {
            unlockRequestedAt = 0;
            syncPending();
            setText(feedbackNode, "The desktop did not confirm the unlock (LockedHint unchanged)");
            if (latest !== null) {
              render(latest, true);
            }
          }
        }, UNLOCK_CONFIRM_UI_MS);
        return fetch(UNLOCK_PATH, {
          method: "POST",
          headers: { "X-Soos-Action": "unlock", "Content-Type": "application/json" },
          body: JSON.stringify(assertionBody(credential)),
        })
          .then(function (response) {
            return response.json().then(function (body) {
              return { status: response.status, result: body.result };
            });
          })
          .then(function (outcome) {
            if (outcome.status !== 202) {
              unlockFailed(outcome.status, outcome.result);
            } else if (outcome.result === "unlock_unconfirmed" && unlockRequestedAt !== 0) {
              // Sent to logind but not confirmed in time: keep waiting for the stream. If the
              // stream already confirmed (unlockRequestedAt cleared), its text stays.
              setText(feedbackNode, "Unlock sent, waiting for the desktop to confirm…");
            }
          });
      });
    })
    .catch(function (error) {
      unlockFailed(0, "cancelled");
      setText(feedbackNode, failureText(error, PASSKEY_ERROR_TEXTS, "Unlock cancelled or failed"));
    });
}

// --- lost mode (a fresh passkey assertion every time; arms only, never clears) ----------

function lostModeFailed(status, result) {
  if (result === "login_required") {
    showLogin("Your session ended, please sign in again");
    return;
  }
  const reasons = {
    unavailable: "The PC could not arm lost mode (is soos-daemon running?)",
    rate_limited: "Too many attempts: please wait a moment",
    forbidden: "Request refused",
  };
  setText(feedbackNode, reasonFor(result, reasons, "Lost mode refused (" + status + ")"));
  lostModeButton.disabled = false;
}

function requestLostMode() {
  if (!browserCapabilities().webauthn) {
    setText(feedbackNode, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  // A deliberate second tap, then the passkey check. The PC can only be taken out of lost
  // mode on the PC itself, by an administrator.
  if (
    !window.confirm(
      "Put the PC in lost mode? Face unlock and presence unlock stop until an administrator " +
        "clears it on the PC. Your password still works."
    )
  ) {
    return;
  }
  lostModeButton.disabled = true;
  setText(feedbackNode, PASSKEY_PROMPTS.lostMode);

  postJson(LOST_MODE_OPTIONS_PATH, "lost-mode-options")
    .then(function (options) {
      if (options.status !== 200) {
        lostModeFailed(options.status, options.result);
        return null;
      }
      return getAssertion(options.body, true).then(function (credential) {
        return postJson(LOST_MODE_PATH, "lost-mode", assertionBody(credential)).then(
          function (outcome) {
            if (outcome.status === 202) {
              setText(
                feedbackNode,
                "Lost mode is on: face unlock and presence unlock are off until an administrator clears it on the PC"
              );
              lostModeButton.disabled = false;
            } else {
              lostModeFailed(outcome.status, outcome.result);
            }
          }
        );
      });
    })
    .catch(function (error) {
      lostModeButton.disabled = false;
      setText(
        feedbackNode,
        failureText(error, PASSKEY_ERROR_TEXTS, "Lost mode cancelled or failed")
      );
    });
}

// --- locate this PC (GitHub #679; a fresh passkey assertion every time) -----------------
// The position is shown on this page only: never stored, cached or sent anywhere else, and no
// map or tile is ever loaded. The "Open in maps" link is built only when the owner taps it and
// handed to the phone's own map app: a geo: URI, or on iPhone and iPad (whose WebKit has no geo:
// handler) an Apple Maps universal link, which iOS opens in the Maps app (GitHub #679).

const LOCATE_PATH = "/api/locate";
const LOCATE_OPTIONS_PATH = "/api/auth/locate/options";
const LOCATE_LABEL = "Locate this PC";
const LOCATE_MAPS_LABEL = "Open in maps";
// The Apple Maps universal link base: a navigation target the owner taps, never fetched by the
// page (no request, no tile); the only https URL of this block.
const LOCATE_APPLE_MAPS_URL = "https://maps.apple.com/";
const locateSection = document.querySelector("section.locate");
const locateButton = locateSection.querySelector(".locate-start");
const locatePositionNode = locateSection.querySelector(".locate-position");
const locateMapsButton = locateSection.querySelector(".locate-maps");
const locateFeedback = locateSection.querySelector(".locate-feedback");
// The last answer, in memory only until the next request or sign-out: { lat, lon } or null.
let locatePosition = null;

function clearLocatePosition() {
  locatePosition = null;
  setText(locatePositionNode, " ");
  locatePositionNode.hidden = true;
  locateMapsButton.hidden = true;
}

function showLocateCard(visible) {
  locateSection.hidden = !visible;
  locateButton.disabled = !(visible && browserCapabilities().webauthn);
  if (!visible) {
    clearLocatePosition();
    setText(locateFeedback, " ");
  }
}

function locateFailed(status, result) {
  if (result === "login_required") {
    showLogin("Your session ended, please sign in again");
    return;
  }
  const reasons = {
    not_found: "Locating is turned off on this PC (set locate = \"on_request\" in remote.toml)",
    locate_unavailable: "The PC has no location service (is GeoClue installed and running?)",
    locate_denied: "The PC's location service refused soos-remote (see the GeoClue settings)",
    locate_timeout: "No position within 15 seconds (Wi-Fi off, or no network near the PC?)",
    locate_no_fix: "The location service gave no usable position",
    locate_busy: "A position is already being looked up",
    rate_limited: "Please wait a few seconds before asking again",
    forbidden: "Request refused",
  };
  setText(locateFeedback, reasonFor(result, reasons, "Locate refused (" + status + ")"));
  locateButton.disabled = false;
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
    setText(locateFeedback, "The PC sent an unreadable position");
    return;
  }
  locatePosition = { lat: lat, lon: lon };
  const at = new Date(body.fixed_at * 1000).toLocaleString();
  setText(
    locatePositionNode,
    lat.toFixed(6) + ", " + lon.toFixed(6) + " (within " + Math.round(body.accuracy_m) + " m, " + at + ")"
  );
  locatePositionNode.hidden = false;
  locateMapsButton.hidden = false;
  setText(locateFeedback, "Position found. Report a theft to the police rather than going there yourself.");
}

function requestLocate() {
  if (!browserCapabilities().webauthn) {
    setText(locateFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  clearLocatePosition();
  locateButton.disabled = true;
  setText(locateFeedback, "Locate this PC. " + PASSKEY_PROMPT_TEXT);
  postJson(LOCATE_OPTIONS_PATH, "locate-options")
    .then(function (options) {
      if (options.status !== 200) {
        locateFailed(options.status, options.result);
        return null;
      }
      return getAssertion(options.body, true).then(function (credential) {
        setText(locateFeedback, "Looking up the position (up to 15 seconds)…");
        return postJson(LOCATE_PATH, "locate", assertionBody(credential)).then(function (outcome) {
          if (outcome.status === 200 && outcome.result === "located") {
            showLocatePosition(outcome.body);
            locateButton.disabled = false;
          } else {
            locateFailed(outcome.status, outcome.result);
          }
        });
      });
    })
    .catch(function (error) {
      locateButton.disabled = false;
      setText(locateFeedback, failureText(error, PASSKEY_ERROR_TEXTS, "Locate cancelled or failed"));
    });
}

// Built only on this tap, from the position in memory; nothing is fetched by the page. iPhone
// and iPad WebKit (the homeScreen probe, also true for iPadOS in desktop mode) has no geo:
// handler, so it gets the Apple Maps universal link; every other platform gets geo:.
function openLocateInMaps() {
  if (locatePosition === null) {
    return;
  }
  const point = locatePosition.lat.toFixed(6) + "," + locatePosition.lon.toFixed(6);
  const link = browserCapabilities().homeScreen
    ? LOCATE_APPLE_MAPS_URL + "?ll=" + point + "&q=" + point
    : "geo:" + point + "?q=" + point;
  window.location.assign(link);
}

setText(locateButton, LOCATE_LABEL);
setText(locateMapsButton, LOCATE_MAPS_LABEL);
locateButton.addEventListener("click", requestLocate);
locateMapsButton.addEventListener("click", openLocateInMaps);
// --- end locate this PC -----------------------------------------------------------------

// --- sign in / sign out (internet access through Tailscale Funnel) ---------------------

// The automatic passkey prompt (GitHub #893, owner decisions of 2026-12-20; ADR 2026-12-20
// "Automatic Passkey Prompt on the Web App Sign-In Screen"). Two triggers arm one attempt each:
// the first screen of the page is the sign-in screen (a fresh load, or the Android app's cold
// start; not an #enroll= landing, whose phone has no passkey yet), or the sign-in screen
// replaces the app (the session ended while the app was open, unless an automatic sign-in
// opened it less than AUTO_SIGN_IN_REPEAT_MS ago). Sign out arms nothing until the next
// successful sign-in, whatever screen comes first. Showing
// the sign-in screen again while signed out (the start-up and pageshow resumes, a return to the
// page) is not a trigger, so there is at most one attempt per trigger and never a loop.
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

// Runs the armed attempt on a visible page: without WebAuthn, or with a ceremony already in
// flight, the attempt is dropped; a hidden page keeps it until the visibilitychange resume
// shows the sign-in screen again. The ceremony is the button's (same challenge, same checks).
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

// The app screen: the first landing is over and a waiting attempt is no longer needed.
function settleAutoSignIn() {
  autoSignInFirstScreen = false;
  autoSignInArmed = false;
}

// The sign-in ceremony, from the button (its click event is the argument) or automatic
// (`automatic === true`). A browser that refuses a prompt without a user gesture and an owner
// who cancels it both reject with NotAllowedError and cannot be told apart, so an automatic
// attempt that ends that way shows no error: the screen keeps its own line and the button.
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
      loginPending = false;
      loginButton.disabled = !browserCapabilities().webauthn;
    });
}

// Sign out also stops this phone's notifications (review RWEB-02, GitHub #616): the PC forgets
// this browser's endpoint (the request of "Disable notifications") before the logout, and the
// browser subscription is dropped in the background, so a slow push service never delays the
// logout. Best effort: every failure is ignored and the logout is always sent.
// Sign out never registers a worker: register() may never settle, which would hold the logout
// back. It reuses the registration already made (registerServiceWorker() then answers at once)
// or looks up an existing one without waiting for any installation; with neither, there is no
// subscription to drop.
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
    });
}

// --- passkey enrollment (tailnet only, with a code from `soos-remote enroll-code`) -----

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

function requestEnroll() {
  if (!browserCapabilities().webauthn) {
    setText(enrollFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  const code = enrollCode.value.trim();
  if (code.length === 0) {
    setText(enrollFeedback, "Type the code printed by soos-remote enroll-code");
    return;
  }
  enrollButton.disabled = true;
  setText(enrollFeedback, PASSKEY_PROMPTS.enroll);
  postJson(REGISTER_OPTIONS_PATH, "register-options", { code: code })
    .then(function (options) {
      if (options.status !== 200) {
        throw fixedError(reasonFor(options.result, {}, "Enrollment refused (" + options.status + ")"));
      }
      if (!browserCapabilities().webauthn) {
        throw fixedError(PASSKEY_UNSUPPORTED_TEXT);
      }
      const o = options.body;
      return navigator.credentials.create({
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
      });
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
      setText(enrollFeedback, "Passkey added");
      fetchPasskeys();
    })
    .catch(function (error) {
      setText(enrollFeedback, failureText(error, ENROLL_ERROR_TEXTS, "Enrollment cancelled"));
    })
    .finally(function () {
      enrollButton.disabled = !browserCapabilities().webauthn;
    });
}

// --- pairing link of `soos-remote phone` (GitHub #735) -----------------------------------
// The QR code opens /#enroll=<code>. The fragment is read once at start, before the tour and
// any request: a well-formed code only pre-fills the enrollment field (never shown, stored or
// sent until the user taps the enroll button), and the fragment is always dropped in place.
// The page then offers the Android app through an intent link that names the package and
// carries the page origin only, with the APK download as the browser fallback. The link sits
// in its own card, shown on every such landing (GitHub #899): storing the PC address in the
// app grants nothing, so the sign-in screen served over Funnel offers it too. Over Funnel one
// fixed line says why the enrollment card is missing.

const ANDROID_APK_URL = "https://github.com/soos-security/soos/releases/latest/download/soos-android.apk";
const OPEN_IN_APP_TEXT = "Open in the soos app";
const PAIRING_FUNNEL_HINT = "Connect Tailscale on this phone, then scan again";
const PAIRING_FUNNEL_NOTE = "This page reached the PC over the internet (Tailscale Funnel), not over your tailnet. Adding a passkey needs Tailscale connected on this phone, with Tailscale DNS on. The soos app can be paired right now with the link below.";
const ENROLL_FRAGMENT = "#enroll=";
const ENROLL_FRAGMENT_PATTERN = /^#enroll=[0-9A-Za-z-]{1,16}$/;

// True once the page was opened by a pairing link.
let enrollLanding = false;

// Returns true on an #enroll= landing, after pre-filling a well-formed code, dropping the
// fragment and showing the pairing card (the intent link) and the Tailscale hint of the
// sign-in screen.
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
  setText(pairingHint, PAIRING_FUNNEL_HINT);
  pairingHint.hidden = false;
  enrollLanding = true;
  return true;
}

// On a pairing landing served over Funnel, the pairing card also says why the page offers no
// enrollment card. The mode comes from the auth state; nothing is requested for it.
function showPairingMode(mode) {
  if (enrollLanding) {
    setText(pairingFunnelNote, PAIRING_FUNNEL_NOTE);
    pairingFunnelNote.hidden = mode !== "funnel";
  }
}

// --- push notifications (iPhone home-screen app or a supporting browser) ---------------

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

function pushSupported() {
  const caps = browserCapabilities();
  return caps.serviceWorker && caps.push && caps.notifications;
}

// The fixed reason this browser cannot subscribe (wording only; the server checks are the
// same for every browser).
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

// The registration with an active worker, or null when registration failed or no worker
// was active within SERVICE_WORKER_READY_TIMEOUT_MS of the call (the timer is armed before
// registering, so a register() that never settles is bounded too).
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

// The delivery sentence of the push card (GitHub #568): the time is the PC clock when the
// phone's receipt arrived, shown in this browser's local time.
function pushReceiptText(receipt, count) {
  const at =
    receipt && typeof receipt.unix_ms === "number" ? new Date(receipt.unix_ms).toLocaleString() : null;
  if (at === null) {
    return ". The push service accepted the last notification; the phone does not confirm receipt";
  }
  if (receipt.current === true) {
    return count > 1
      ? ". Every device confirmed the last notification, latest at " + at
      : ". Delivered to the phone at " + at;
  }
  return ". The push service accepted the last notification; not yet confirmed by the phone (last delivered to the phone at " + at + ")";
}

function renderPush(view) {
  pushView = view;
  if (!view || view.state === "disabled") {
    pushSection.hidden = true;
    return;
  }
  const firstShow = pushSection.hidden;
  pushSection.hidden = false;
  // Motion hook (W6): the device list staggers on its first render after the card appears.
  pushDevices.classList.toggle("stagger-once", firstShow);
  while (pushDevices.firstChild) {
    pushDevices.removeChild(pushDevices.firstChild);
  }
  pushHint.hidden = true;
  if (!pushSupported()) {
    setText(pushStateNode, pushUnsupportedText(PUSH_UNSUPPORTED_TEXT));
    pushEnableButton.hidden = true;
    pushTestButton.hidden = true;
    pushDisableButton.hidden = true;
    return;
  }
  if (view.state !== "active") {
    if (view.reason === "store_missing") {
      setText(
        pushStateNode,
        "The notification store was removed on the PC — run soos-remote push reset"
      );
    } else {
      setText(pushStateNode, "Notifications are unavailable on the PC");
    }
    pushEnableButton.hidden = true;
    pushTestButton.hidden = true;
    pushDisableButton.hidden = true;
    return;
  }
  const count = typeof view.subscriptions === "number" ? view.subscriptions : 0;
  let text =
    count === 0
      ? "No device receives notifications yet"
      : count === 1
        ? "1 device receives notifications"
        : count + " devices receive notifications";
  if (view.sender === "unavailable") {
    text += ". Push sender not running on the PC";
  } else if (view.last_delivery === "rejected") {
    text += ". The push service refused the last notification — see setup";
  } else if (view.last_delivery === "failed") {
    text += ". The last notification could not be sent";
  } else if (view.last_delivery === "delivered") {
    // GitHub #568: "delivered" is the push service's acceptance; only the phone's own receipt
    // (view.receipt, sent by the service worker) says that the phone got the message.
    text += pushReceiptText(view.receipt, count);
  }
  setText(pushStateNode, text);
  const devices = Array.isArray(view.devices) ? view.devices : [];
  devices.forEach(function (device) {
    const item = document.createElement("li");
    const service = labelOf(PUSH_SERVICES, device.service);
    const when =
      typeof device.created_unix_s === "number"
        ? new Date(device.created_unix_s * 1000).toLocaleString()
        : "?";
    setText(item, service + " device, enabled " + when);
    pushDevices.appendChild(item);
  });
  pushHint.hidden = devices.length === 0;
  pushEnableButton.hidden = false;
  pushTestButton.hidden = count === 0;
  pushDisableButton.hidden = count === 0;
}

// Keeps the PC in sync with this phone's subscription; a subscription made with an older
// key (after soos-remote push reset) is dropped locally and must be enabled again. A
// subscription whose key the browser does not expose is kept and re-sent.
function syncSubscription(view) {
  if (view.state !== "active" || !pushSupported() || Notification.permission !== "granted") {
    return;
  }
  registerServiceWorker()
    .then(function (registration) {
      return registration === null ? null : registration.pushManager.getSubscription();
    })
    .then(function (subscription) {
      if (subscription === null) {
        return null;
      }
      if (serverKeyMatch(subscription, view.public_key) === "different") {
        return subscription.unsubscribe().then(function () {
          setText(pushFeedback, "Notifications must be re-enabled on this phone");
          pushEnableButton.hidden = false;
        });
      }
      return postJson(PUSH_SUBSCRIBE_PATH, "push-subscribe", subscription.toJSON());
    })
    .catch(function () {
      return null;
    });
}

function fetchPush() {
  fetch(PUSH_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(function (view) {
      renderPush(view);
      syncSubscription(view);
    })
    .catch(function () {
      pushSection.hidden = true;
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
  try {
    const permission = await Notification.requestPermission();
    if (permission !== "granted") {
      setText(pushFeedback, PUSH_BLOCKED_TEXT);
      return;
    }
    // The button is off only from a granted permission on, and the rest of the tap ends
    // within SERVICE_WORKER_READY_TIMEOUT_MS (never held by an open permission prompt).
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
    setText(pushFeedback, "Notifications enabled on this phone");
  } catch (error) {
    setText(pushFeedback, failureText(error, PUSH_ERROR_TEXTS, "Notifications not enabled"));
  } finally {
    pushEnableButton.disabled = false;
    fetchPush();
  }
}

function sendTestNotification() {
  pushTestButton.disabled = true;
  postJson(PUSH_TEST_PATH, "push-test")
    .then(function (outcome) {
      if (outcome.status === 202) {
        setText(pushFeedback, "Test notification sent");
      } else {
        setText(pushFeedback, reasonFor(outcome.result, PUSH_REASONS, "Refused (" + outcome.status + ")"));
      }
    })
    .catch(function () {
      setText(pushFeedback, "The PC is unreachable");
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
        setText(pushFeedback, "Notifications disabled on this phone");
      } else if (outcome) {
        setText(pushFeedback, reasonFor(outcome.result, PUSH_REASONS, "Refused (" + outcome.status + ")"));
      }
    })
    .catch(function () {
      setText(pushFeedback, "Notifications not disabled");
    })
    .finally(function () {
      pushDisableButton.disabled = false;
      fetchPush();
    });
}

// --- live camera view (ADR 2026-10-07) --------------------------------------------------

const CAMERA_PATH = "/api/camera";
const CAMERA_OPTIONS_PATH = "/api/auth/camera/options";
const CAMERA_START_PATH = "/api/camera/start";
const CAMERA_STOP_PATH = "/api/camera/stop";
const CAMERA_BOUNDARY = "--soosframe";
// Largest JPEG part accepted (the server never sends more).
const CAMERA_MAX_PART_BYTES = 524288;
// Largest amount of unparsed stream bytes kept; beyond it the view is aborted.
const CAMERA_MAX_BUFFER_BYTES = 1048576;
const CAMERA_START_LABEL = "Start camera view";
const CAMERA_STOP_LABEL = "Stop camera view";
const CAMERA_STREAM_PATTERN = /^\/api\/camera\/stream\/[A-Za-z0-9_-]{43}$/;
const CAMERA_LIVE_TEXT = "Live view of the PC camera (tap the image for full screen)";
const CAMERA_UNSUPPORTED_TEXT =
  "This browser cannot show the live camera view (no streamed download or image decoding): use Safari, Chrome, Firefox or Samsung Internet";
// Stage class of the portrait mode (the image turned by 90°); landscape has no class.
const CAMERA_PORTRAIT_CLASS = "camera-portrait";

const CAMERA_REASONS = {
  camera_refused:
    "The PC refused the camera view (check the [preview] settings and that you are logged in at the PC)",
  camera_unavailable: "The camera of the PC is unavailable, try again",
  camera_format_unsupported: "The camera format of the PC is not supported",
  view_in_progress: "A camera view is already in progress",
  camera_tailnet_only: "Camera view is available on the tailnet only",
  camera_disabled:
    "The camera view is off on the PC (camera_view in remote.toml, or the soos kill switch)",
  session_unlocked:
    "The camera view works only while the PC is locked (camera_view_unlocked in remote.toml)",
  no_session: "No session on the PC",
  view_token_rejected: "The camera view expired, start it again",
  passkey_rejected: "The passkey was not accepted, try again",
  device_bound_required:
    "The camera view needs a device-bound passkey or security key (device_bound_actions in remote.toml)",
};

let camera = null;
let cameraController = null;
let cameraDecoding = false;
// True in portrait mode; kept for the page lifetime, never stored.
let cameraPortrait = false;
let cameraFull = false;

function cameraReason(result, status) {
  return reasonFor(result, CAMERA_REASONS, "Camera view refused (" + status + ")");
}

function buildCameraCard() {
  if (camera !== null) {
    return camera;
  }
  const section = document.createElement("section");
  section.className = "card camera";
  section.hidden = true;
  section.setAttribute("aria-live", "polite");
  const title = document.createElement("h2");
  setText(title, "Camera");
  const stateLine = document.createElement("p");
  stateLine.className = "detail";
  setText(stateLine, " ");
  const stage = document.createElement("div");
  stage.className = "camera-stage";
  stage.hidden = true;
  const canvas = document.createElement("canvas");
  canvas.className = "camera-canvas";
  canvas.width = 0;
  canvas.height = 0;
  canvas.tabIndex = 0;
  canvas.setAttribute("role", "button");
  canvas.setAttribute("aria-label", "Live camera image, toggle full screen");
  const tools = document.createElement("div");
  tools.className = "camera-tools";
  const orientationButton = document.createElement("button");
  orientationButton.type = "button";
  orientationButton.className = "camera-tool";
  const closeButton = document.createElement("button");
  closeButton.type = "button";
  closeButton.className = "camera-tool";
  closeButton.hidden = true;
  closeButton.setAttribute("aria-label", "Exit full screen");
  setText(closeButton, "✕");
  tools.appendChild(orientationButton);
  tools.appendChild(closeButton);
  stage.appendChild(canvas);
  stage.appendChild(tools);
  const startButton = document.createElement("button");
  startButton.type = "button";
  setText(startButton, CAMERA_START_LABEL);
  const stopButton = document.createElement("button");
  stopButton.type = "button";
  stopButton.className = "secondary";
  stopButton.hidden = true;
  setText(stopButton, CAMERA_STOP_LABEL);
  const feedback = document.createElement("p");
  feedback.className = "feedback";
  feedback.setAttribute("role", "status");
  setText(feedback, " ");
  section.appendChild(title);
  section.appendChild(stateLine);
  section.appendChild(stage);
  section.appendChild(startButton);
  section.appendChild(stopButton);
  section.appendChild(feedback);
  pushSection.parentNode.insertBefore(section, pushSection.nextSibling);
  startButton.addEventListener("click", startCameraView);
  canvas.addEventListener("click", toggleCameraFullscreen);
  canvas.addEventListener("keydown", function (event) {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      toggleCameraFullscreen();
    }
  });
  orientationButton.addEventListener("click", toggleCameraOrientation);
  closeButton.addEventListener("click", function () {
    exitCameraFullscreen(true);
  });
  stopButton.addEventListener("click", function () {
    stopCameraView("Camera view stopped");
  });
  camera = {
    section: section,
    stateLine: stateLine,
    stage: stage,
    canvas: canvas,
    orientationButton: orientationButton,
    closeButton: closeButton,
    startButton: startButton,
    stopButton: stopButton,
    feedback: feedback,
  };
  applyCameraOrientation(camera);
  return camera;
}

// Applies the current mode; the button names the mode it switches to.
function applyCameraOrientation(c) {
  c.stage.classList.toggle(CAMERA_PORTRAIT_CLASS, cameraPortrait);
  setText(c.orientationButton, cameraPortrait ? "Landscape" : "Portrait");
  c.orientationButton.setAttribute(
    "aria-label",
    cameraPortrait ? "Switch to landscape mode" : "Switch to portrait mode"
  );
}

function toggleCameraOrientation() {
  cameraPortrait = !cameraPortrait;
  applyCameraOrientation(buildCameraCard());
}

function fullscreenElement() {
  return document.fullscreenElement || document.webkitFullscreenElement || null;
}

// Presentation only. The caller writes `cameraFull` first; `apply` reads the CURRENT flag
// (never a captured argument), so a quick exit and re-entry cannot leave a stale overlay.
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

// The full-screen classes of the current `cameraFull` flag (the View Transition callback).
function applyCameraFull() {
  const c = buildCameraCard();
  c.stage.classList.toggle("camera-full", cameraFull);
  document.documentElement.classList.toggle("camera-lock", cameraFull);
  c.closeButton.hidden = !cameraFull;
}

function elementFullscreenAvailable(stage) {
  return typeof (stage.requestFullscreen || stage.webkitRequestFullscreen) === "function";
}

// Full screen for the open view: the stage becomes a fixed overlay (iPhone Safari has no
// element fullscreen) and, where available, the element fullscreen of the browser. The
// overlay-only path grows in a View Transition (Docs/UI_MOTION.md W8); with element
// fullscreen the browser animates, and the request stays inside the tap's activation.
function enterCameraFullscreen() {
  const c = buildCameraCard();
  if (cameraController === null || cameraFull) {
    return;
  }
  cameraFull = true;
  if (!elementFullscreenAvailable(c.stage)) {
    withViewTransition(applyCameraFull);
    return;
  }
  applyCameraFull();
  const request = c.stage.requestFullscreen || c.stage.webkitRequestFullscreen;
  if (typeof request === "function") {
    try {
      const pending = request.call(c.stage);
      if (pending && typeof pending.catch === "function") {
        pending.catch(function () {
          // Refused by the browser: the overlay stays.
        });
      }
    } catch (_) {
      // Refused by the browser: the overlay stays.
    }
  }
}

// `animate` is true only for a tap or Escape on the CSS overlay; an exit caused by the view
// ending (endCameraView: stop, error, stall) or by the browser applies the classes directly.
function exitCameraFullscreen(animate) {
  const c = buildCameraCard();
  cameraFull = false;
  if (animate === true && !elementFullscreenAvailable(c.stage)) {
    withViewTransition(applyCameraFull);
    return;
  }
  applyCameraFull();
  if (fullscreenElement() === c.stage) {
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
  const c = buildCameraCard();
  const context = c.canvas.getContext("2d");
  if (context) {
    context.clearRect(0, 0, c.canvas.width, c.canvas.height);
  }
  c.canvas.width = 0;
  c.canvas.height = 0;
}

function renderCamera(view) {
  const c = buildCameraCard();
  if (signedOut || !view || view.enabled !== true) {
    c.section.hidden = true;
    return;
  }
  c.section.hidden = false;
  if (view.reachable === false) {
    setText(c.stateLine, "Camera view is available on the tailnet only");
    c.startButton.hidden = true;
    c.stopButton.hidden = true;
    return;
  }
  const caps = browserCapabilities();
  if (!(caps.streams && caps.imageBitmap)) {
    setText(c.stateLine, CAMERA_UNSUPPORTED_TEXT);
    c.startButton.hidden = true;
    c.stopButton.hidden = true;
    return;
  }
  if (!caps.webauthn) {
    c.startButton.disabled = true;
    setText(c.feedback, PASSKEY_UNSUPPORTED_TEXT);
  }
  const streaming = cameraController !== null;
  c.startButton.hidden = streaming;
  c.stopButton.hidden = !streaming;
  if (streaming) {
    setText(c.stateLine, CAMERA_LIVE_TEXT);
  } else if (view.state === "idle") {
    setText(c.stateLine, "Up to " + view.max_view_s + " s at " + view.fps + " frames per second");
  } else {
    setText(c.stateLine, "A camera view is in progress");
  }
}

// --- find my PC (GitHub #678) -----------------------------------------------------------

const RING_PATH = "/api/ring";
const RING_OPTIONS_PATH = "/api/auth/ring/options";
const RING_START_PATH = "/api/ring/start";
const RING_STOP_PATH = "/api/ring/stop";
const RING_POLL_MS = 1000;
const RING_START_LABEL = "Ring the PC";
const RING_STOP_LABEL = "Stop the ring";
// The output word of the PC picks one of two fixed sentences; anything else gets the third.
const RING_OUTPUT_TEXTS = {
  internal_speaker: "Ringing on the PC speakers",
  default_output: "Ringing on the current output",
};
const RING_OUTPUT_UNKNOWN_TEXT = "Ringing";
const RING_IDLE_TEXT = "Makes the PC play an alarm at the volume you choose.";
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
  if (typeof result === "string" && Object.prototype.hasOwnProperty.call(RING_REASONS, result)) {
    return RING_REASONS[result];
  }
  return RING_GENERIC_TEXT;
}

function ringSelectedVolume() {
  return Number.parseInt(ringVolume.value, 10);
}

function ringSelectedDuration() {
  return Number.parseInt(ringDuration.value, 10);
}

function ringState(view) {
  if (view.state === "ringing") {
    const text = Object.prototype.hasOwnProperty.call(RING_OUTPUT_TEXTS, view.output)
      ? RING_OUTPUT_TEXTS[view.output]
      : RING_OUTPUT_UNKNOWN_TEXT;
    const left = Number.isInteger(view.remaining_s) ? ", " + view.remaining_s + " s left" : "";
    return text + left;
  }
  if (view.state === "starting") {
    return "Starting the ring…";
  }
  if (view.state === "stopping") {
    return "Stopping the ring…";
  }
  return RING_IDLE_TEXT;
}

function renderRing(view) {
  ringView = view;
  if (signedOut || !view || view.enabled !== true) {
    ringSection.hidden = true;
    stopRingPolling();
    return;
  }
  ringSection.hidden = false;
  const busy = view.state !== "idle";
  const caps = browserCapabilities();
  setText(ringStateNode, ringState(view));
  ringStartButton.hidden = busy;
  ringStopButton.hidden = !busy;
  ringStartButton.disabled = !caps.webauthn || view.reachable === false;
  if (!caps.webauthn) {
    setText(ringFeedback, PASSKEY_UNSUPPORTED_TEXT);
  }
  // Poll only while a ring runs or changes state; once idle, a new ring can start at once.
  if (busy) {
    startRingPolling();
  } else {
    stopRingPolling();
  }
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
  return fetch(RING_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(renderRing)
    .catch(function () {
      stopRingPolling();
    });
}

function requestRing() {
  if (!browserCapabilities().webauthn) {
    setText(ringFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  // A deliberate second tap, then the passkey check: a stray tap must never sound the alarm.
  if (!window.confirm("Ring the PC now? It will play a loud alarm.")) {
    return;
  }
  ringStartButton.disabled = true;
  setText(ringFeedback, PASSKEY_PROMPTS.ring);
  const volume = ringSelectedVolume();
  const duration = ringSelectedDuration();
  postJson(RING_OPTIONS_PATH, "ring-options")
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
      if (outcome.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return;
      }
      if (outcome.status !== 200) {
        throw fixedError(ringReason(outcome.result));
      }
      setText(ringFeedback, "The PC is ringing");
    })
    .catch(function (error) {
      setText(ringFeedback, failureText(error, PASSKEY_ERROR_TEXTS, RING_GENERIC_TEXT));
    })
    .finally(function () {
      fetchRing();
    });
}

function stopRing() {
  ringStopButton.disabled = true;
  postJson(RING_STOP_PATH, "ring-stop")
    .then(function (outcome) {
      if (outcome.status !== 200) {
        setText(ringFeedback, ringReason(outcome.result));
      } else if (outcome.body.restored === false) {
        setText(ringFeedback, RING_RESTORE_FAILED_TEXT);
      } else {
        setText(ringFeedback, "The ring stopped");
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
  setText(ringVolumeValue, String(ringSelectedVolume()));
}

// --- intruder alarm (GitHub #743) -------------------------------------------------------

const INTRUDER_PATH = "/api/intruder-alarm";
const INTRUDER_ARM_PATH = "/api/intruder-alarm/arm";
const INTRUDER_DISARM_OPTIONS_PATH = "/api/auth/intruder-alarm/disarm/options";
const INTRUDER_DISARM_PATH = "/api/intruder-alarm/disarm";
const INTRUDER_THRESHOLD_OPTIONS_PATH = "/api/auth/intruder-alarm/threshold/options";
const INTRUDER_THRESHOLD_PATH = "/api/intruder-alarm/threshold";
const INTRUDER_MIN_THRESHOLD = 1;
const INTRUDER_MAX_THRESHOLD = 10;
const INTRUDER_MAX_REMAINING_S = 30;
const INTRUDER_OFF_TEXT = "Off. Arm it before you leave the PC.";
const INTRUDER_ARMED_ONE_TEXT =
  "Armed: after 1 wrong password on the lock screen, the PC rings at full volume for 30 seconds.";
const INTRUDER_ARMED_PREFIX = "Armed: after ";
const INTRUDER_ARMED_SUFFIX =
  " wrong passwords on the lock screen, the PC rings at full volume for 30 seconds.";
const INTRUDER_ARMED_FALLBACK_TEXT = "Armed.";
const INTRUDER_COUNT_PREFIX = " Wrong passwords so far: ";
const INTRUDER_NOT_WATCHING_TEXT = "Armed, but the PC cannot count lock-screen passwords right now.";
const INTRUDER_STARTING_TEXT = "The intruder alarm is starting…";
const INTRUDER_RINGING_PREFIX = "The intruder alarm is ringing (";
const INTRUDER_RINGING_SUFFIX = " s left).";
const INTRUDER_RINGING_TEXT = "The intruder alarm is ringing.";
const INTRUDER_FLASHING_TEXT =
  "The alarm went off. The lock screen keeps flashing until you disarm the alarm or the PC is unlocked.";
const INTRUDER_UNREADABLE_TEXT =
  "The saved alarm setting on the PC could not be read; it is treated as off. Arm it again.";
const INTRUDER_ARM_LABEL = "Arm the alarm";
const INTRUDER_DISARM_LABEL = "Disarm the alarm";
const INTRUDER_STOP_LABEL = "Stop the alarm";
const INTRUDER_REFUSED_TEXT = "The request was refused";
const INTRUDER_STOPPED_TEXT = "Disarmed, and the alarm stopped.";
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
// The phone-set threshold (GitHub #839): fixed English feedback; {N} is the validated value.
const INTRUDER_THRESHOLD_SAVED_PREFIX = "Saved: the alarm now goes off after ";
const INTRUDER_THRESHOLD_SAVED_SUFFIX = " wrong passwords.";
const INTRUDER_THRESHOLD_SAVED_ONE_TEXT = "Saved: the alarm now goes off after 1 wrong password.";
const INTRUDER_THRESHOLD_UNCHANGED_PREFIX = "Already set to ";
const INTRUDER_THRESHOLD_RESULTS = {
  threshold_out_of_range: "Choose a number from 1 to 10.",
};
let intruderTimer = null;
// The threshold the status reports, a choice not saved yet, and a save in flight: polling
// never overwrites a pending choice.
let intruderThresholdValue = null;
let intruderThresholdDirty = false;
let intruderThresholdBusy = false;

function hasKey(table, key) {
  return typeof key === "string" && Object.prototype.hasOwnProperty.call(table, key);
}

// An integer of the status inside [min, max], else null (the clause is dropped).
function boundedInteger(value, min, max) {
  return Number.isInteger(value) && value >= min && value <= max ? value : null;
}

function intruderArmedText(view) {
  const threshold = boundedInteger(view.threshold, 1, INTRUDER_MAX_THRESHOLD);
  let text = INTRUDER_ARMED_FALLBACK_TEXT;
  if (threshold === 1) {
    text = INTRUDER_ARMED_ONE_TEXT;
  } else if (threshold !== null) {
    text = INTRUDER_ARMED_PREFIX + threshold + INTRUDER_ARMED_SUFFIX;
  }
  const count = boundedInteger(view.count, 0, INTRUDER_MAX_THRESHOLD);
  if (count !== null && count > 0) {
    text += INTRUDER_COUNT_PREFIX + count + ".";
  }
  return text;
}

function intruderBannerText(view) {
  if (view.state === "triggered") {
    return INTRUDER_STARTING_TEXT;
  }
  const remaining = boundedInteger(view.remaining_s, 0, INTRUDER_MAX_REMAINING_S);
  return remaining === null
    ? INTRUDER_RINGING_TEXT
    : INTRUDER_RINGING_PREFIX + remaining + INTRUDER_RINGING_SUFFIX;
}

function renderIntruder(view) {
  if (signedOut || !view || view.enabled !== true) {
    intruderSection.hidden = true;
    stopIntruderPolling();
    return;
  }
  intruderSection.hidden = false;
  const armed = view.armed === true;
  const active = armed && (view.state === "triggered" || view.state === "ringing");
  // The siren ended but the lock screen keeps flashing (spec §2b.5): no siren to stop.
  const flashing = armed && view.state === "flashing";
  let stateText = INTRUDER_OFF_TEXT;
  if (armed) {
    stateText = view.watching === true ? intruderArmedText(view) : INTRUDER_NOT_WATCHING_TEXT;
  }
  setText(intruderStateNode, stateText);
  let reasonText = null;
  if (view.state_file === "unreadable") {
    reasonText = INTRUDER_UNREADABLE_TEXT;
  } else if (armed && hasKey(INTRUDER_REASONS, view.reason)) {
    reasonText = INTRUDER_REASONS[view.reason];
  }
  intruderReasonNode.hidden = reasonText === null;
  setText(intruderReasonNode, reasonText === null ? " " : reasonText);
  intruderBanner.hidden = !(active || flashing);
  let bannerText = " ";
  if (active) {
    bannerText = intruderBannerText(view);
  } else if (flashing) {
    bannerText = INTRUDER_FLASHING_TEXT;
  }
  setText(intruderBanner, bannerText);
  renderIntruderThreshold(view);
  intruderArmButton.hidden = armed;
  intruderDisarmButton.hidden = !armed;
  intruderStopButton.hidden = !active;
  // Poll only while the alarm fires, rings or flashes, and only while the page is visible.
  if ((active || flashing) && document.visibilityState === "visible") {
    startIntruderPolling();
  } else {
    stopIntruderPolling();
  }
}

function renderIntruderThreshold(view) {
  intruderThresholdValue = boundedInteger(view.threshold, INTRUDER_MIN_THRESHOLD, INTRUDER_MAX_THRESHOLD);
  if (!intruderThresholdDirty && !intruderThresholdBusy && intruderThresholdValue !== null) {
    intruderThresholdSelect.value = String(intruderThresholdValue);
  }
  updateIntruderThresholdSave();
}

// Save is enabled only for a choice that differs from the status value, with nothing in flight.
function updateIntruderThresholdSave() {
  intruderThresholdSelect.disabled = intruderThresholdBusy;
  intruderThresholdSave.disabled =
    intruderThresholdBusy ||
    intruderThresholdValue === null ||
    Number(intruderThresholdSelect.value) === intruderThresholdValue;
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
  return fetch(INTRUDER_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(renderIntruder)
    .catch(function () {
      stopIntruderPolling();
    });
}

// The fixed text of an arm or disarm answer (never the raw result word).
function intruderResultText(outcome) {
  const body = outcome.body || {};
  if (outcome.status === 200 && outcome.result === "disarmed" && body.stopped === true) {
    return body.restored === false ? INTRUDER_RESTORE_FAILED_TEXT : INTRUDER_STOPPED_TEXT;
  }
  if (hasKey(INTRUDER_RESULTS, outcome.result)) {
    return INTRUDER_RESULTS[outcome.result];
  }
  if (hasKey(PASSKEY_REASONS, outcome.result)) {
    return PASSKEY_REASONS[outcome.result];
  }
  return INTRUDER_REFUSED_TEXT;
}

function armIntruder() {
  intruderArmButton.disabled = true;
  postJson(INTRUDER_ARM_PATH, "intruder-arm")
    .then(function (outcome) {
      if (outcome.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return;
      }
      setText(intruderFeedback, intruderResultText(outcome));
    })
    .catch(function () {
      setText(intruderFeedback, INTRUDER_REFUSED_TEXT);
    })
    .finally(function () {
      intruderArmButton.disabled = false;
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
  intruderDisarmButton.disabled = true;
  setText(intruderFeedback, PASSKEY_PROMPTS.intruderDisarm);
  postJson(INTRUDER_DISARM_OPTIONS_PATH, "intruder-disarm-options")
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
      if (outcome.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return;
      }
      setText(intruderFeedback, intruderResultText(outcome));
    })
    .catch(function (error) {
      setText(intruderFeedback, failureText(error, PASSKEY_ERROR_TEXTS, INTRUDER_REFUSED_TEXT));
    })
    .finally(function () {
      intruderDisarmButton.disabled = false;
      fetchIntruder();
    });
}

// The fixed text of a threshold answer (never the raw result word).
function intruderThresholdText(outcome) {
  const body = outcome.body || {};
  const n = boundedInteger(body.threshold, INTRUDER_MIN_THRESHOLD, INTRUDER_MAX_THRESHOLD);
  if (outcome.status === 200 && n !== null && outcome.result === "threshold_set") {
    return n === 1
      ? INTRUDER_THRESHOLD_SAVED_ONE_TEXT
      : INTRUDER_THRESHOLD_SAVED_PREFIX + n + INTRUDER_THRESHOLD_SAVED_SUFFIX;
  }
  if (outcome.status === 200 && n !== null && outcome.result === "threshold_unchanged") {
    return INTRUDER_THRESHOLD_UNCHANGED_PREFIX + n + ".";
  }
  if (hasKey(INTRUDER_THRESHOLD_RESULTS, outcome.result)) {
    return INTRUDER_THRESHOLD_RESULTS[outcome.result];
  }
  return intruderResultText(outcome);
}

// The threshold change (GitHub #839): a fresh user-verified passkey check every time, like the
// disarm; the select and the button stay disabled during the ceremony.
function saveIntruderThreshold() {
  if (!browserCapabilities().webauthn) {
    setText(intruderFeedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  const threshold = Number(intruderThresholdSelect.value);
  intruderThresholdBusy = true;
  updateIntruderThresholdSave();
  setText(intruderFeedback, PASSKEY_PROMPTS.intruderThreshold);
  postJson(INTRUDER_THRESHOLD_OPTIONS_PATH, "intruder-threshold-options")
    .then(function (options) {
      if (options.status !== 200) {
        throw fixedError(intruderThresholdText(options));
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
      if (outcome.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return;
      }
      if (outcome.status === 200) {
        intruderThresholdDirty = false;
      }
      setText(intruderFeedback, intruderThresholdText(outcome));
    })
    .catch(function (error) {
      setText(intruderFeedback, failureText(error, PASSKEY_ERROR_TEXTS, INTRUDER_REFUSED_TEXT));
    })
    .finally(function () {
      intruderThresholdBusy = false;
      updateIntruderThresholdSave();
      fetchIntruder();
    });
}

// Stopping a ringing alarm needs no passkey and goes through the ring stop; it stays armed.
function stopIntruderRing() {
  intruderStopButton.disabled = true;
  postJson(RING_STOP_PATH, "ring-stop")
    .then(function (outcome) {
      const body = outcome.body || {};
      if (outcome.status !== 200) {
        setText(intruderFeedback, ringReason(outcome.result));
      } else if (body.restored === false) {
        setText(intruderFeedback, RING_RESTORE_FAILED_TEXT);
      } else if (hasKey(INTRUDER_STOP_RESULTS, outcome.result)) {
        setText(intruderFeedback, INTRUDER_STOP_RESULTS[outcome.result]);
      } else {
        setText(intruderFeedback, INTRUDER_REFUSED_TEXT);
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

// --- passkeys (GitHub #478) -----------------------------------------------------------

const PASSKEY_BACKUP_LABELS = {
  synced: "synced",
  sync_capable: "sync-capable, not backed up",
  device_bound: "this device only",
};
const PASSKEYS_HINT_TEXT =
  "A passkey you do not know? Remove it on the PC: soos-remote passkeys list, then soos-remote passkeys remove N";

let passkeysCard = null;

// The passkeys card is built here, like the camera card (no element id in index.html).
function buildPasskeysCard() {
  if (passkeysCard !== null) {
    return passkeysCard;
  }
  const section = document.createElement("section");
  section.className = "card";
  section.hidden = true;
  const title = document.createElement("h2");
  setText(title, "Passkeys");
  const summary = document.createElement("p");
  summary.className = "detail";
  setText(summary, " ");
  const list = document.createElement("ul");
  const hint = document.createElement("p");
  hint.className = "detail";
  setText(hint, PASSKEYS_HINT_TEXT);
  section.appendChild(title);
  section.appendChild(summary);
  section.appendChild(list);
  section.appendChild(hint);
  pushSection.parentNode.insertBefore(section, pushSection);
  passkeysCard = { section: section, summary: summary, list: list };
  return passkeysCard;
}

// Number, fingerprint, backup class and registration time of every passkey, as
// `soos-remote passkeys list` prints them; nothing else is ever received.
function renderPasskeys(view) {
  const card = buildPasskeysCard();
  const passkeys = view && Array.isArray(view.passkeys) ? view.passkeys : [];
  clearChildren(card.list);
  setText(
    card.summary,
    passkeys.length === 0
      ? "No passkey registered"
      : passkeys.length === 1
        ? "1 passkey can sign in, unlock and view the camera"
        : passkeys.length + " passkeys can sign in, unlock and view the camera"
  );
  passkeys.forEach(function (entry) {
    const item = document.createElement("li");
    const number = typeof entry.number === "number" ? entry.number : "?";
    const fingerprint = typeof entry.fingerprint === "string" ? entry.fingerprint : "?";
    const backup = labelOf(PASSKEY_BACKUP_LABELS, entry.backup);
    const when =
      typeof entry.created_unix_s === "number"
        ? new Date(entry.created_unix_s * 1000).toLocaleString()
        : "?";
    setText(item, "Passkey " + number + " (" + fingerprint + "), " + backup + ", added " + when);
    card.list.appendChild(item);
  });
  card.section.hidden = false;
}

function fetchPasskeys() {
  if (signedOut) {
    return;
  }
  fetch(PASSKEYS_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(renderPasskeys)
    .catch(function () {
      buildPasskeysCard().section.hidden = true;
    });
}

function fetchCamera() {
  if (signedOut) {
    return;
  }
  fetch(CAMERA_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(renderCamera)
    .catch(function () {
      buildCameraCard().section.hidden = true;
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
      const c = buildCameraCard();
      if (cameraController !== controller) {
        bitmap.close();
        return;
      }
      if (c.canvas.width !== bitmap.width || c.canvas.height !== bitmap.height) {
        c.canvas.width = bitmap.width;
        c.canvas.height = bitmap.height;
      }
      const context = c.canvas.getContext("2d");
      if (context) {
        context.drawImage(bitmap, 0, 0);
      }
      bitmap.close();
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

function endCameraView(message) {
  const c = buildCameraCard();
  const controller = cameraController;
  cameraController = null;
  if (controller !== null) {
    controller.abort();
  }
  exitCameraFullscreen();
  c.stage.hidden = true;
  clearCameraCanvas();
  c.startButton.disabled = !browserCapabilities().webauthn;
  if (message) {
    setText(c.feedback, message);
  }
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

function openCameraStream(path) {
  const c = buildCameraCard();
  const controller = new AbortController();
  cameraController = controller;
  setText(c.feedback, "Starting the camera…");
  return fetch(path, {
    headers: { "X-Soos-Action": "camera-stream" },
    signal: controller.signal,
    cache: "no-store",
  })
    .then(function (response) {
      if (response.status !== 200) {
        return response
          .json()
          .catch(function () {
            return {};
          })
          .then(function (body) {
            throw fixedError(cameraReason(body.result, response.status));
          });
      }
      const type = response.headers.get("Content-Type") || "";
      if (type.indexOf("application/octet-stream") !== 0 || !response.body) {
        throw fixedError("The camera stream is malformed");
      }
      setText(c.feedback, " ");
      c.startButton.hidden = true;
      c.stopButton.hidden = false;
      c.stage.hidden = false;
      setText(c.stateLine, CAMERA_LIVE_TEXT);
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
  const c = buildCameraCard();
  if (!browserCapabilities().webauthn) {
    setText(c.feedback, PASSKEY_UNSUPPORTED_TEXT);
    return;
  }
  // A deliberate second tap, then the passkey check: a stray tap must never turn the camera on.
  if (!window.confirm("Start the live camera view of the PC? Its camera light turns on.")) {
    return;
  }
  c.startButton.disabled = true;
  setText(c.feedback, PASSKEY_PROMPTS.cameraView);
  postJson(CAMERA_OPTIONS_PATH, "camera-options")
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
    .then(function (response) {
      return response
        .json()
        .catch(function () {
          return {};
        })
        .then(function (body) {
          return { status: response.status, body: body };
        });
    })
    .then(function (outcome) {
      if (outcome.body.result === "login_required") {
        showLogin("Your session ended, please sign in again");
        return null;
      }
      if (outcome.status !== 200) {
        throw fixedError(cameraReason(outcome.body.result, outcome.status));
      }
      const path = outcome.body.stream_path;
      if (typeof path !== "string" || !CAMERA_STREAM_PATTERN.test(path)) {
        throw fixedError("The PC answered an unexpected camera address");
      }
      return openCameraStream(path);
    })
    .catch(function (error) {
      setText(c.feedback, failureText(error, PASSKEY_ERROR_TEXTS, "Camera view cancelled"));
      fetchCamera();
    })
    .finally(function () {
      c.startButton.disabled = !browserCapabilities().webauthn;
    });
}

// --- feature tour (ADR 2026-10-17, GitHub #414) -----------------------------------------

// Fixed English text only: the tour reads no server data, makes no request and switches
// nothing. The six features shared with the soos-gui tour keep its titles, explanations and
// "Off:" lines (crates/gui-onboarding/src/onboarding.rs); "where" says where to turn a feature off
// (manual edits name every key that depends on it, which soos-remote would refuse otherwise),
// and "target" names the card of this page that "Show it on this page" moves to ("" for none).
const TOUR_INTRO_TITLE = "Welcome to soos";
const TOUR_INTRO_TEXT =
  "This page shows the lock state of your PC and lets this phone act on it. The next steps explain each feature it offers, what it exposes and where to turn it off. The tour itself changes no setting.";
const TOUR_INTRO_NOTE =
  "This browser only remembers that you closed the tour, nothing else. You can reopen it at any time with Feature tour at the bottom of the page.";
const TOUR_STEPS = [
  {
    title: "Phone companion",
    text: "A small service in your user session shows the lock state of this PC on your phone and lets you lock it remotely. It listens only on a local socket that Tailscale publishes to devices of your tailnet.",
    off: "Off: the service is stopped and disabled; the phone page is unreachable.",
    where:
      "On the PC: Features in the soos desktop app, or run as your own user: systemctl --user disable --now soos-remote.service",
    target: "",
  },
  {
    title: "Battery level",
    text: "The status card shows the battery level of the PC, whether it is charging and whether it is plugged in. The PC reads it from its power supply information; nothing else about the hardware is sent.",
    off: "Off: the PC stops reading its battery and the line disappears from this page.",
    where:
      "On the PC: set battery_status = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service",
    target: "status",
  },
  {
    title: "Remote lock and unlock",
    text: "Locking from the phone is always available while the companion runs. Unlocking from the phone additionally needs a passkey check (Face ID, fingerprint or screen lock) every time, and is refused while a security key mode requires the key.",
    off: "Off: the phone can still lock this PC, never unlock it.",
    where:
      "Unlock, on the PC: Features in the soos desktop app, or set allow_unlock = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service. Locking stays available while the companion runs.",
    target: "status",
  },
  {
    title: "Find my PC",
    text: "The phone can make this PC play one loud alarm at the volume and for the time you choose, to find it. After a passkey check every time, the PC plays the alarm, keeps the volume up while it rings, and restores the previous volume when it ends. An unlock on the PC stops it, and so does the Stop button.",
    off: "Off: the phone can no longer make this PC ring; a ring in progress still ends on its own.",
    where:
      "On the PC: set ring = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service, or run setup.sh --ring off. A running ring stops with Stop the ring or when it times out.",
    target: "ring",
  },
  {
    title: "Internet access",
    text: "Tailscale Funnel makes the phone page reachable from the Internet without the VPN app on the phone. Every action still needs your passkey, but the page is then exposed beyond your tailnet.",
    off: "Off: requests from the Internet are refused with 403, so only devices signed in to your tailnet can use the page; the public Funnel listener stays published until you run tailscale funnel --https=443 off on this PC.",
    where:
      "On this phone, Sign out ends this phone's session. On the PC: Features in the soos desktop app, or set allow_funnel = false and camera_view_funnel = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service",
    target: "logout",
  },
  {
    title: "Failed-password history",
    text: "This page lists failed password attempts on the PC, read from the system journal: the time, the source (lock screen, sudo, login), the account class and the count, never the typed text.",
    off: "Off: the PC stops reading the journal and the list disappears; push alerts and offline alerts depend on it and stop too.",
    where:
      "On the PC: set password_alerts = false, push_notifications = false and offline_alerts = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service",
    target: "alerts",
  },
  {
    title: "Push alerts",
    text: "Failed password attempts on this PC are pushed to your phone as notifications. Alerts carry the time, source, account and count, never the typed text.",
    off: "Off: no notification is sent; alerts remain visible on the phone page.",
    where:
      "This phone only: Disable notifications in the Notifications card. Every device, on the PC: Features in the soos desktop app, or set push_notifications = false and offline_alerts = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service",
    target: "push",
  },
  {
    title: "Live camera view",
    text: "You can watch the PC camera live from the phone, for a limited time and after a passkey check per view. Nothing is recorded or stored.",
    off: "Off: the phone can no longer open the camera of this PC.",
    where:
      "On the PC: Features in the soos desktop app, or set camera_view = false and camera_view_funnel = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service. A running view stops with Stop camera view or when you leave this page.",
    target: "camera",
  },
  {
    title: "Offline alerts",
    text: "Your phone is told when this PC comes back online after being offline, with how long it was away. It uses the push alerts, so those must stay on.",
    off: "Off: no offline history is recorded and no back-online notification is sent; push alerts keep working.",
    where:
      "On the PC: Features in the soos desktop app, or set offline_alerts = false in ~/.config/soos/remote.toml, then run: systemctl --user restart soos-remote.service",
    target: "offline",
  },
];
const TOUR_NEXT_LABEL = "Next";
const TOUR_DONE_LABEL = "Done";
const TOUR_BACK_LABEL = "Back";
const TOUR_SKIP_LABEL = "Skip tour";
const TOUR_SHOW_LABEL = "Show it on this page";
const TOUR_REPLAY_LABEL = "Feature tour";
const TOUR_REGION_LABEL = "Feature tour";

// soos-tour-storage:begin
// The only storage of the page (owner decision of 2026-10-17 on GitHub #363): one key whose
// only value is a fixed word, meaning "the tour was closed once in this browser"; nothing
// personal. Every access, the property read included (it throws when site data is blocked),
// sits in the one try block: a blocked or failing storage reads as "not seen", so the tour
// shows again and is dismissed as usual.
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

let tour = null;
// The page shown: 0 is the introduction, 1..TOUR_STEPS.length the features.
let tourIndex = 0;
// True once the first-run tour was offered in this page lifetime.
let tourOffered = false;
// True while a tour opened from the Feature tour button is shown (the focus goes back to it).
let tourReplayed = false;

// Builds the tour card (top of the page, hidden) and the Feature tour button of the footer.
function buildTourCard() {
  if (tour !== null) {
    return tour;
  }
  const section = document.createElement("section");
  section.className = "card tour";
  section.hidden = true;
  section.setAttribute("aria-label", TOUR_REGION_LABEL);
  const counter = document.createElement("p");
  counter.className = "tour-step";
  const title = document.createElement("h2");
  title.tabIndex = -1;
  const text = document.createElement("p");
  text.className = "tour-text";
  const off = document.createElement("p");
  off.className = "detail";
  const where = document.createElement("p");
  where.className = "banner tour-where";
  const showButton = document.createElement("button");
  showButton.type = "button";
  showButton.className = "secondary";
  setText(showButton, TOUR_SHOW_LABEL);
  const nav = document.createElement("div");
  nav.className = "tour-nav";
  const backButton = document.createElement("button");
  backButton.type = "button";
  backButton.className = "secondary";
  setText(backButton, TOUR_BACK_LABEL);
  const nextButton = document.createElement("button");
  nextButton.type = "button";
  setText(nextButton, TOUR_NEXT_LABEL);
  nav.appendChild(backButton);
  nav.appendChild(nextButton);
  const skipButton = document.createElement("button");
  skipButton.type = "button";
  skipButton.className = "secondary";
  setText(skipButton, TOUR_SKIP_LABEL);
  section.appendChild(counter);
  section.appendChild(title);
  section.appendChild(text);
  section.appendChild(off);
  section.appendChild(where);
  section.appendChild(showButton);
  section.appendChild(nav);
  section.appendChild(skipButton);
  loginSection.parentNode.insertBefore(section, loginSection);
  const replayButton = document.createElement("button");
  replayButton.type = "button";
  replayButton.className = "tour-replay";
  setText(replayButton, TOUR_REPLAY_LABEL);
  const footer = document.querySelector("footer");
  if (footer !== null) {
    footer.insertBefore(replayButton, footer.firstChild);
  }
  replayButton.addEventListener("click", openTour);
  nextButton.addEventListener("click", tourNext);
  backButton.addEventListener("click", tourBack);
  showButton.addEventListener("click", showTourTarget);
  skipButton.addEventListener("click", closeTour);
  tour = {
    section: section,
    counter: counter,
    title: title,
    text: text,
    off: off,
    where: where,
    showButton: showButton,
    backButton: backButton,
    nextButton: nextButton,
    skipButton: skipButton,
    replayButton: replayButton,
  };
  return tour;
}

// True when neither the node nor any ancestor is hidden.
function shownOnPage(node) {
  for (let n = node; n !== null && n !== document.body; n = n.parentNode) {
    if (n.hidden === true) {
      return false;
    }
  }
  return true;
}

// The card of this page a step points to, or null when it is not shown right now.
function tourTarget(name) {
  let node = null;
  if (name === "status") {
    node = statusCard;
  } else if (name === "logout") {
    node = logoutButton;
  } else if (name === "alerts") {
    node = alertsSection;
  } else if (name === "push") {
    node = pushSection;
  } else if (name === "offline") {
    node = offlineSection;
  } else if (name === "camera" && camera !== null) {
    node = camera.section;
  } else if (name === "ring") {
    node = ringSection;
  }
  return node !== null && shownOnPage(node) ? node : null;
}

function renderTour() {
  const t = buildTourCard();
  const index = Math.max(0, Math.min(tourIndex, TOUR_STEPS.length));
  const total = TOUR_STEPS.length + 1;
  tourIndex = index;
  setText(t.counter, "Step " + (index + 1) + " of " + total);
  if (index === 0) {
    setText(t.title, TOUR_INTRO_TITLE);
    setText(t.text, TOUR_INTRO_TEXT);
    setText(t.off, TOUR_INTRO_NOTE);
    setText(t.where, " ");
    t.where.hidden = true;
    t.showButton.hidden = true;
  } else {
    const step = TOUR_STEPS[index - 1];
    setText(t.title, step.title);
    setText(t.text, step.text);
    setText(t.off, step.off);
    setText(t.where, step.where);
    t.where.hidden = false;
    t.showButton.hidden = tourTarget(step.target) === null;
  }
  t.backButton.hidden = index === 0;
  t.skipButton.hidden = index === TOUR_STEPS.length;
  setText(t.nextButton, index === TOUR_STEPS.length ? TOUR_DONE_LABEL : TOUR_NEXT_LABEL);
}

// Opens the tour on its introduction and moves the focus to its title; `event` is set when
// the Feature tour button opened it.
function openTour(event) {
  const t = buildTourCard();
  tourReplayed = event !== undefined;
  tourIndex = 0;
  renderTour();
  t.section.hidden = false;
  t.title.focus();
}

// Skip, Done, Escape or a link: the card is hidden first (the focus goes back to the Feature
// tour button when the tour was opened from it), then the closed tour is remembered.
function closeTour() {
  const t = buildTourCard();
  t.section.hidden = true;
  if (tourReplayed) {
    tourReplayed = false;
    t.replayButton.focus();
  }
  tourStorage(true);
}

function tourNext() {
  if (tourIndex >= TOUR_STEPS.length) {
    closeTour();
    return;
  }
  tourIndex += 1;
  renderTour();
}

function tourBack() {
  const t = buildTourCard();
  if (tourIndex > 0) {
    tourIndex -= 1;
    renderTour();
  }
  if (tourIndex === 0) {
    // The Back button is now hidden: keep the focus in the card.
    t.nextButton.focus();
  }
}

// Closes the tour and moves the focus (and so the scroll position) to the card of the step;
// nothing is clicked or changed.
function showTourTarget() {
  const step = TOUR_STEPS[tourIndex - 1];
  const node = step === undefined ? null : tourTarget(step.target);
  if (node === null) {
    renderTour();
    return;
  }
  closeTour();
  if (node.tabIndex < 0 && !node.hasAttribute("tabindex")) {
    node.setAttribute("tabindex", "-1");
  }
  node.focus();
}

// The first-run tour: once per page lifetime, when this browser does not remember it.
function offerTour() {
  if (tourOffered) {
    return;
  }
  tourOffered = true;
  if (!tourStorage()) {
    openTour();
  }
}

// Escape closes an open tour (a camera full screen takes Escape first).
function tourKeydown(event) {
  if (event.key === "Escape" && !cameraFull && tour !== null && !tour.section.hidden) {
    closeTour();
  }
}

// --- life cycle -----------------------------------------------------------------------

function resume() {
  fetch(AUTH_STATE_PATH, { method: "GET", cache: "no-store" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("status " + response.status);
      }
      return response.json();
    })
    .then(function (state) {
      showPairingMode(state.mode);
      if (state.mode === "funnel" && state.authenticated !== true) {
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
      render(latest === null ? { state: "unreachable" } : latest, false);
    });
}

setText(lockButton, LOCK_LABEL);
setText(unlockButton, UNLOCK_LABEL);
setText(lostModeButton, LOST_MODE_LABEL);
setText(pushEnableButton, PUSH_ENABLE_LABEL);
setText(pushTestButton, PUSH_TEST_LABEL);
setText(pushDisableButton, PUSH_DISABLE_LABEL);
setText(ringStartButton, RING_START_LABEL);
setText(ringStopButton, RING_STOP_LABEL);
setText(intruderArmButton, INTRUDER_ARM_LABEL);
setText(intruderDisarmButton, INTRUDER_DISARM_LABEL);
setText(intruderStopButton, INTRUDER_STOP_LABEL);
lockButton.addEventListener("click", requestLock);
unlockButton.addEventListener("click", requestUnlock);
lostModeButton.addEventListener("click", requestLostMode);
loginButton.addEventListener("click", requestLogin);
logoutButton.addEventListener("click", requestLogout);
enrollButton.addEventListener("click", requestEnroll);
alertsAckButton.addEventListener("click", requestAlertsAck);
pushEnableButton.addEventListener("click", enableNotifications);
pushTestButton.addEventListener("click", sendTestNotification);
pushDisableButton.addEventListener("click", disableNotifications);
ringStartButton.addEventListener("click", requestRing);
ringStopButton.addEventListener("click", stopRing);
ringVolume.addEventListener("input", ringVolumeChanged);
intruderArmButton.addEventListener("click", armIntruder);
intruderDisarmButton.addEventListener("click", disarmIntruder);
intruderThresholdSelect.addEventListener("change", function () {
  intruderThresholdDirty = Number(intruderThresholdSelect.value) !== intruderThresholdValue;
  updateIntruderThresholdSave();
});
intruderThresholdSave.addEventListener("click", saveIntruderThreshold);
intruderStopButton.addEventListener("click", stopIntruderRing);
document.addEventListener("visibilitychange", function () {
  if (document.visibilityState === "visible") {
    resume();
  } else {
    closeStream();
    stopRingPolling();
    stopIntruderPolling();
    stopCameraView("Camera view stopped (page hidden)");
  }
});
window.addEventListener("pagehide", function () {
  stopCameraView(null);
});
document.addEventListener("fullscreenchange", cameraFullscreenChanged);
document.addEventListener("webkitfullscreenchange", cameraFullscreenChanged);
// The tour listener runs first, so an Escape that leaves the camera full screen keeps the tour.
document.addEventListener("keydown", tourKeydown);
document.addEventListener("keydown", function (event) {
  if (event.key === "Escape" && cameraFull) {
    exitCameraFullscreen(true);
  }
});
// No first-run tour on an #enroll= landing: it would cover the enroll card while the code runs
// (it is not marked as seen either).
// No automatic passkey prompt either: a phone following the pairing link has no passkey yet.
if (readEnrollLanding()) {
  tourOffered = true;
  autoSignInOnLanding = false;
}
buildTourCard();
window.addEventListener("pageshow", resume);
setInterval(renderUpdated, TICK_MS);
registerServiceWorker();
resume();
