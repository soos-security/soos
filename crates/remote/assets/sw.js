// soos remote companion: Web Push service worker (ADR 2026-10-06 "Web Push Notifications
// for Failed-Password Alerts Through a Separate Sender Unit").
//
// It shows notifications and, on pushsubscriptionchange only, re-sends the renewed
// subscription once to /api/push/subscribe (ADR 2026-10-09 "Android Support for the
// `soos-remote` Phone Companion and Web Push"). On push, its only request is one delivery
// receipt for a message shown as current, and its only storage is the highest message
// sequence number it has seen (the delivery block below, GitHub #568 follow-ups). Every
// push shows one notification (Safari revokes the permission after a push without a visible
// notification); an absent or unreadable payload shows a generic text, and a late or undated
// alert or back-online notice a fixed late text (GitHub #568). Payloads are mutable
// Declarative Web Push, so Safari runs this check too; the event time is read from
// notification.data.t, which WebKit keeps, never from notification.timestamp, which it
// drops. A notification carries counts, classes and the event time only, never a typed
// password; a back-online notice carries a reason, a duration and its time only (ADR
// 2026-10-13); an activity notice carries
// counts of passkey changes, Internet unlocks and Internet rings only (GitHub #478). A tap
// focuses the open app and sends it one fixed word, or opens the page on its Activity tab.
"use strict";

const FALLBACK_TITLE = "soos";
const FALLBACK_BODY = "New security alert — open soos";
// Same-origin images the browser loads when it displays a notification (Android).
const ICON_PATH = "/icon-192.png";
const BADGE_PATH = "/badge-96.png";
// The page's subscription route and action (PUSH_SUBSCRIBE_PATH, ACTION_PUSH_SUBSCRIBE).
const SUBSCRIBE_PATH = "/api/push/subscribe";
// The server's subscribe body limit (MAX_PUSH_SUBSCRIBE_BODY_BYTES).
const SUBSCRIBE_BODY_LIMIT = 2048;
const SUBSCRIBE_ACTION = "push-subscribe";
// One attempt, bounded: no retry, no timer left behind.
const RESUBSCRIBE_TIMEOUT_MS = 10000;

// The tags of the payload kinds; the server sets the same value as notification.tag.
const KNOWN_TAGS = ["soos-alerts", "soos-test", "soos-online", "soos-activity"];
// Freshness (GitHub #568): the push service may hold a message for PUSH_TTL_S (the server's
// PUSH_TTL_S) and, as operator, deliver a stored one again later. An alert summary or a
// back-online notice whose event time (notification.data.t, never notification.timestamp:
// WebKit's declarative parser drops timestamp, so event.notification.timestamp is the
// display time there and every replay would look fresh) is older than the TTL plus
// PUSH_FRESHNESS_SLACK_MS (the server's constant) by the phone clock, or that has no valid
// time, shows this fixed text under its own tag instead, so it never replaces a current alert.
const PUSH_TTL_S = 43200;
const PUSH_FRESHNESS_SLACK_MS = 3600000;
const TIMED_TAGS = ["soos-alerts", "soos-online"];
const LATE_TAG = "soos-late";
const LATE_BODY = "Late or repeated notification — open soos for current alerts";

// soos-delivery-block:begin
// GitHub #568 follow-ups (ADR 2026-12-12 "Web Push Sequence Numbers and Authenticated Delivery
// Receipts"): the only storage and the only push-time request of this worker.
//
// Storage: one IndexedDB database with one object store holding one integer under one key,
// the highest message sequence number seen (notification.data.s); never a message text, a
// time or a tag. A message whose number is not above it is late or repeated. The read, the
// comparison and the write happen in one readwrite transaction, so two pushes never both
// pass with the same number.
//
// Receipt: after a message is shown as current, one bounded POST of {"s", "r"} (the
// message's number and receipt tag, both from the encrypted payload) to the same origin; the
// answer is ignored, a failure is silent, never retried.
const SEQUENCE_DB = "soos-push";
const SEQUENCE_STORE = "sequence";
const SEQUENCE_KEY = "highest";
// The server's MAX_PUSH_SEQUENCE (Number.MAX_SAFE_INTEGER).
const MAX_SEQUENCE = 9007199254740991;
// The server's PUSH_RECEIPT_PATH, ACTION_PUSH_RECEIPT and MAX_PUSH_RECEIPT_BODY_BYTES.
const RECEIPT_PATH = "/api/push/receipt";
const RECEIPT_ACTION = "push-receipt";
const RECEIPT_BODY_LIMIT = 128;
const RECEIPT_TAG_PATTERN = /^[A-Za-z0-9_-]{22}$/;
const RECEIPT_TIMEOUT_MS = 10000;

function validSequence(value) {
  return Number.isSafeInteger(value) && value > 0 && value <= MAX_SEQUENCE;
}

function validReceipt(value) {
  return typeof value === "string" && RECEIPT_TAG_PATTERN.test(value);
}

// Resolves true when seq is above the stored highest number (and stores it), false when it is
// not (late or repeated); rejects when the storage cannot be used.
function acceptSequence(seq) {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open(SEQUENCE_DB, 1);
    opening.onupgradeneeded = () => {
      opening.result.createObjectStore(SEQUENCE_STORE);
    };
    opening.onerror = () => reject(opening.error);
    opening.onblocked = () => reject(new Error("blocked"));
    opening.onsuccess = () => {
      const db = opening.result;
      let current = false;
      try {
        const tx = db.transaction(SEQUENCE_STORE, "readwrite");
        const store = tx.objectStore(SEQUENCE_STORE);
        const read = store.get(SEQUENCE_KEY);
        read.onsuccess = () => {
          const highest = read.result;
          current = !(validSequence(highest) && seq <= highest);
          if (current) {
            store.put(seq, SEQUENCE_KEY);
          }
        };
        tx.oncomplete = () => {
          db.close();
          resolve(current);
        };
        tx.onerror = () => {
          db.close();
          reject(tx.error);
        };
        tx.onabort = () => {
          db.close();
          reject(tx.error);
        };
      } catch (error) {
        db.close();
        reject(error);
      }
    };
  });
}

// The exact request shape of the receipt; the response is ignored and the timer is cleared on
// both outcomes.
function postReceipt(seq, receipt) {
  const body = JSON.stringify({ s: seq, r: receipt });
  if (new TextEncoder().encode(body).length > RECEIPT_BODY_LIMIT) {
    return Promise.resolve(null);
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), RECEIPT_TIMEOUT_MS);
  return fetch(RECEIPT_PATH, {
    method: "POST",
    headers: { "X-Soos-Action": RECEIPT_ACTION, "Content-Type": "application/json" },
    body: body,
    credentials: "same-origin",
    cache: "no-store",
    signal: controller.signal,
  }).finally(() => clearTimeout(timer));
}
// soos-delivery-block:end

// What a push shows when its sequence number is not above the highest one seen.
const LATE_NOTIFICATION = { title: FALLBACK_TITLE, body: LATE_BODY, tag: LATE_TAG, timestamp: undefined };

function validTime(value) {
  return typeof value === "number" && Number.isFinite(value);
}

function isLate(timestamp, now) {
  return !validTime(timestamp) || now - timestamp > PUSH_TTL_S * 1000 + PUSH_FRESHNESS_SLACK_MS;
}

// The event time the server put in notification.data.t; undefined when absent.
function eventTime(notification) {
  const data = notification.data;
  return data && typeof data === "object" ? data.t : undefined;
}

function knownTag(notification) {
  return notification && KNOWN_TAGS.indexOf(notification.tag) !== -1 ? notification.tag : null;
}

// The notification of a push: the raw payload (event.data) or, for a mutable Declarative Web
// Push message, the proposed notification (event.notification; event.data is then null).
// A message from this companion carries its sequence number and receipt tag in
// notification.data (s, r): the result then names them (seq, receipt) for the sequence check
// and the receipt. A present but invalid number or tag shows the late text (fail closed); a
// message without a number (sent before the follow-ups of GitHub #568) is checked by time only
// and sends no receipt.
function readNotification(event) {
  let title = FALLBACK_TITLE;
  let body = FALLBACK_BODY;
  let tag = "soos-alerts";
  let timestamp;
  let seq;
  let receipt;
  try {
    let notification = null;
    if (event.data) {
      const data = event.data.json();
      notification = data && data.notification ? data.notification : null;
      if (data && data.soos && data.soos.kind === "test") {
        tag = "soos-test";
      }
      if (data && data.soos && data.soos.kind === "back_online") {
        tag = "soos-online";
      }
      if (data && data.soos && data.soos.kind === "activity") {
        tag = "soos-activity";
      }
      // The tag decides the kind only when the payload has no soos object.
      if (!(data && data.soos) && knownTag(notification)) {
        tag = knownTag(notification);
      }
    } else if (event.notification) {
      notification = event.notification;
      tag = knownTag(notification) || tag;
    }
    if (notification) {
      if (typeof notification.title === "string" && notification.title) {
        title = notification.title;
      }
      if (typeof notification.body === "string" && notification.body) {
        body = notification.body;
      }
      timestamp = eventTime(notification);
      if (TIMED_TAGS.indexOf(tag) !== -1 && isLate(timestamp, Date.now())) {
        return LATE_NOTIFICATION;
      }
      const data = notification.data;
      if (data && typeof data === "object" && (data.s !== undefined || data.r !== undefined)) {
        if (!validSequence(data.s) || !validReceipt(data.r)) {
          return LATE_NOTIFICATION;
        }
        seq = data.s;
        receipt = data.r;
      }
    }
  } catch (_) {
    return { title: FALLBACK_TITLE, body: FALLBACK_BODY, tag: "soos-alerts", timestamp: undefined };
  }
  return { title, body, tag, timestamp: validTime(timestamp) ? timestamp : undefined, seq, receipt };
}

// The notification after the sequence check: a sequenced message not above the highest number
// seen is late or repeated; when the storage cannot be used, the time check alone decides.
function checkSequence(read) {
  if (read.seq === undefined) {
    return Promise.resolve(read);
  }
  return acceptSequence(read.seq).then(
    (current) => (current ? read : LATE_NOTIFICATION),
    () => read
  );
}

// One receipt for a sequenced message shown as current; silent on any failure.
function sendReceipt(shown) {
  if (shown.seq === undefined || shown.receipt === undefined) {
    return Promise.resolve(null);
  }
  return Promise.resolve()
    .then(() => postReceipt(shown.seq, shown.receipt))
    .catch(() => null);
}

self.addEventListener("push", (event) => {
  const read = readNotification(event);
  event.waitUntil(
    checkSequence(read).then((shown) =>
      self.registration
        .showNotification(shown.title, {
          body: shown.body,
          tag: shown.tag,
          renotify: true,
          icon: ICON_PATH,
          badge: BADGE_PATH,
          lang: "en",
          timestamp: shown.timestamp,
        })
        .then(() => sendReceipt(shown))
    )
  );
});

// The renewed subscription: the browser's own, else one made with the old key; null when the
// old key is unknown (the page re-subscribes on its next "Enable notifications").
function renewedSubscription(event) {
  if (event.newSubscription) {
    return Promise.resolve(event.newSubscription);
  }
  const old = event.oldSubscription;
  const key = old && old.options ? old.options.applicationServerKey : null;
  if (!key) {
    return Promise.resolve(null);
  }
  return self.registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
}

// The exact request shape of the page's postJson(PUSH_SUBSCRIBE_PATH, "push-subscribe", ...);
// the response is ignored and the timer is cleared on both outcomes.
function postSubscription(subscription) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), RESUBSCRIBE_TIMEOUT_MS);
  return fetch(SUBSCRIBE_PATH, {
    method: "POST",
    headers: { "X-Soos-Action": SUBSCRIBE_ACTION, "Content-Type": "application/json" },
    body: JSON.stringify(subscription.toJSON()),
    credentials: "same-origin",
    cache: "no-store",
    signal: controller.signal,
  }).finally(() => clearTimeout(timer));
}

// The renewed subscription, naming the endpoint it replaces when the body still fits the limit
// (the server then removes the stale endpoint in the same store update). Without an old
// subscription, or when the body would be too large, the request is the plain re-subscription.
function renewalPayload(subscription, old) {
  const json = subscription.toJSON();
  if (old && typeof old.endpoint === "string" && old.endpoint !== json.endpoint) {
    const withOld = Object.assign({}, json, { replacesEndpoint: old.endpoint });
    if (new TextEncoder().encode(JSON.stringify(withOld)).length <= SUBSCRIBE_BODY_LIMIT) {
      return { toJSON: () => withOld };
    }
  }
  return subscription;
}

// Silent: a refusal (off-tailnet, expired Funnel session, full store) is swallowed; the page
// re-sends the subscription on its next open.
self.addEventListener("pushsubscriptionchange", (event) => {
  event.waitUntil(
    renewedSubscription(event)
      .then((subscription) =>
        subscription === null
          ? null
          : postSubscription(renewalPayload(subscription, event.oldSubscription))
      )
      .catch(() => null)
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((windows) => {
      for (const client of windows) {
        if ("focus" in client) {
          client.postMessage("activity");
          return client.focus();
        }
      }
      return self.clients.openWindow("/#activity");
    })
  );
});
