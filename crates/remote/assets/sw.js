// soos remote companion: Web Push service worker (ADR 2026-10-06 "Web Push Notifications
// for Failed-Password Alerts Through a Separate Sender Unit").
//
// It shows notifications and, on pushsubscriptionchange only, re-sends the renewed
// subscription once to /api/push/subscribe (ADR 2026-10-09 "Android Support for the
// `soos-remote` Phone Companion and Web Push"). The worker makes no request on push. Every
// push shows one notification (Safari revokes the permission after a push without a visible
// notification); an absent or unreadable payload shows a generic text, and a late or undated
// alert or back-online notice a fixed late text (GitHub #568). Payloads are mutable
// Declarative Web Push, so Safari runs this check too; the event time is read from
// notification.data.t, which WebKit keeps, never from notification.timestamp, which it
// drops. A notification carries counts, classes and the event time only, never a typed
// password; a back-online notice carries a reason, a duration and its time only (ADR
// 2026-10-13); an activity notice carries
// counts of passkey changes, Internet unlocks and Internet rings only (GitHub #478). A tap
// focuses the open app or opens the start page of this origin.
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
function readNotification(event) {
  let title = FALLBACK_TITLE;
  let body = FALLBACK_BODY;
  let tag = "soos-alerts";
  let timestamp;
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
        return { title: FALLBACK_TITLE, body: LATE_BODY, tag: LATE_TAG, timestamp: undefined };
      }
    }
  } catch (_) {
    return { title: FALLBACK_TITLE, body: FALLBACK_BODY, tag: "soos-alerts", timestamp: undefined };
  }
  return { title, body, tag, timestamp: validTime(timestamp) ? timestamp : undefined };
}

self.addEventListener("push", (event) => {
  const shown = readNotification(event);
  event.waitUntil(
    self.registration.showNotification(shown.title, {
      body: shown.body,
      tag: shown.tag,
      renotify: true,
      icon: ICON_PATH,
      badge: BADGE_PATH,
      lang: "en",
      timestamp: shown.timestamp,
    })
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
          return client.focus();
        }
      }
      return self.clients.openWindow("/");
    })
  );
});
