# Remote Companion (`soos-remote`)

> Crate: `crates/remote` (`soos-remote`, GitHub #339, ADR 2026-10-05 "Remote Companion `soos-remote`",
> ADR 2026-10-06 "Remote Unlock in `soos-remote`", ADR 2026-10-06 "Tailscale Funnel Access and
> In-House Passkey Authentication for `soos-remote`", ADR 2026-10-06 "Failed-Password Alerts in
> `soos-remote` From the System Journal", ADR 2026-10-06 "Web Push Notifications for
> Failed-Password Alerts Through a Separate Sender Unit", ADR 2026-10-07 "Live Camera View in
> `soos-remote` Through the Daemon Preview Channel", ADR 2026-10-07 "Live Battery Level in
> `soos-remote`", GitHub #346)
> Scope: a **user-level** service that shows the owner's phone the real-time lock status of the
> desktop session, offers a remote **lock** and, only when `allow_unlock = true`, a remote
> **unlock** protected by a passkey (Face ID, fingerprint or screen lock) on every request (section 2a). Optionally it is
> also reachable from the internet through Tailscale Funnel, behind a passkey login (section
> 2b). When `password_alerts = true` the page also lists failed password attempts made on the
> PC (section 2c), never the typed password, and with `push_notifications = true` sends them to
> the phone as push notifications even when the app is closed (section 2d). With
> `camera_view = true` and the daemon's `[preview] remote_view = true` it also shows a live view
> of the PC camera after a passkey check (section 2f), never recorded. The tab PC also shows the
> PC's battery level, charge state and mains presence (section 2g, on by default,
> `battery_status = false` turns it off). Nothing else (see "Out of scope").
> Source of truth: `crates/remote/src/lib.rs` (constants; the WebAuthn and Web Push crypto
> constants are defined in `crates/web-crypto/src/lib.rs`, the HTTP head, body and camera-stream
> framing constants in `crates/companion-http/src/lib.rs`, the battery reader constants in
> `crates/power-supply/src/lib.rs`, the journal parsing and alert history bounds in
> `crates/password-alerts/src/lib.rs` (with the lock-screen bounds), and the push store and
> scheduler bounds and the offline history bounds in `crates/push-core/src/lib.rs`, and the
> passkey store, web-session, enrolment-code and passkey baseline bounds in
> `crates/companion-credentials/src/lib.rs`, and the host, identity and Funnel header bounds,
> the `allowed_logins` bound and the challenge store bounds in
> `crates/companion-identity/src/lib.rs`, all re-exported, GitHub #671),
> `crates/web-crypto/src` (WebAuthn verification, Web Push encryption, CSPRNG seam), `crates/preview-jpeg/src`
> (the JPEG path of the live camera view, its constants and `CameraWidth`, re-exported),
> `crates/companion-http/src/http.rs` (HTTP/1.1 parsing and response encoding),
> `crates/power-supply/src` (battery level reader), `crates/companion-state/src` (the
> owner-checked state-file primitives of every store file and the `UnixClock`/`BoxFuture`
> aliases, re-exported at their former paths), `crates/password-alerts/src` (the journal
> parser and classifier, the correlator, the alert history and the acknowledgement file of
> section 2c, the push trigger rule and the lock-screen resolution, re-exported at their former
> paths; the `journalctl` adapter and the alerts runtime stay in `crates/remote/src/journal.rs`
> and `alerts.rs`), `crates/push-core/src` (the
> push subscription store, the coalescing scheduler, the notification payloads and notices, the
> transport seam and the view types of section 2d, and the back-online notice vocabulary, the
> reading classifier, the tracker, the network store and the view types of section 2j,
> re-exported at their former paths; the sender socket client, the push runtime and the
> dispatcher stay in `crates/remote/src/push.rs`, the bus reads and the offline runtime in
> `crates/remote/src/offline.rs`), `crates/companion-credentials/src` (the passkey store file,
> the passkey-set baseline watch, the enrolment code file and the web sessions, re-exported at
> their former paths), `crates/companion-identity/src` (the host, identity and Funnel
> classification checks, `TailscaleLogin` and the WebAuthn challenge store, re-exported at their
> former paths), `crates/companion-audit/src` (the fixed-text audit lines, target
> `soos_remote::audit`, re-exported at their former path), `crates/remote/src/config.rs`
> (configuration keys), `crates/remote/src/server.rs` (request handling). If this document and
> the code disagree, report the drift: the invariant `remote_companion_contract` pins the parts
> of this page the acceptance criteria rely on (matrix rows RMC1–RMC44, walkthroughs 185, 186
> and 187); `remote_passkey_contract` pins the Funnel and passkey parts; `remote_alerts_contract`
> pins the failed-password alerts (rows RMC45–RMC59, walkthrough 188); `remote_push_contract`
> pins the push notifications (rows RMC60–RMC74, walkthrough 189); `remote_camera_contract`
> pins the live camera view (rows RLC1–RLC16, walkthrough 191); `remote_android_contract` pins
> the Android support (rows RAN1–RAN12, walkthrough 193, section 2h).

---

## 1. What it is, and what it is not

`soos-remote` is a small HTTP/1.1 server that:

- listens on **one Unix socket** (`0600`, inside a `0700` directory under `$XDG_RUNTIME_DIR`)
  and never opens a network socket itself (`RestrictAddressFamilies=AF_UNIX AF_NETLINK` in the
  unit: `AF_NETLINK` only lets `getifaddrs` list the host's addresses, section 8); the
  optional `soos-push-sender` system service (section 2d) is the only part of the companion that makes
  outbound HTTPS requests, to three push services only;
- is reached from the phone through the owner's Tailscale tailnet (`tailscale serve`
  terminates HTTPS with the node's `*.ts.net` certificate and proxies to the socket) and,
  only when `allow_funnel = true`, from the public internet through `tailscale funnel` on
  port 443 (same name, same certificate, section 2b);
- reads the session state from systemd-logind (`LockedHint`, `IdleHint`, `IdleSinceHint`,
  `Active`) over the pinned system bus, exactly like the daemon's presence worker;
- can ask logind to **lock** the owner's local session (`Manager.LockSession`);
- when `allow_unlock = true`, can ask logind to **unlock** it (`Manager.UnlockSession`,
  section 2a), only after a fresh passkey assertion with user verification (Face ID, fingerprint or screen lock);
- verifies WebAuthn passkeys itself (ES256, attestation `none`, pure-Rust RustCrypto code, no
  OpenSSL, no external service);
- when `password_alerts = true`, follows the system journal through a `journalctl` child
  process and shows failed password attempts made on the PC (section 2c);
- when `push_notifications = true`, encrypts a short summary of each new burst of failed
  attempts for the phone and hands it to `soos-push-sender`, which delivers it as a standard
  Web Push notification (section 2d);
- when `camera_view = true`, asks `soos-daemon` for preview frames over its Unix socket
  (`RequestKind::PreviewFrame`) and streams them as JPEG to the page after a fresh passkey
  assertion (section 2f).
- unless `battery_status = false`, reads the battery level, charge state and mains presence
  from `/sys/class/power_supply` (read-only, bounded) and shows them on the tab PC
  (section 2g).
- when `ring = true`, can make the PC play one fixed alarm at a chosen volume so that you find
  it (the Find my PC section below), only after a fresh passkey assertion with user
  verification, by running the PipeWire or PulseAudio command line tools of the user session.

It runs as the session owner, never as root. It is **not** a camera owner (it never opens
`/dev/video*`), a recorder (no frame, snapshot or video is ever stored), a second face
verifier or a way to view the camera after a full logout. `pam_soos.so` and the IPC wire format
are untouched; the daemon only gained the opt-in `[preview] remote_view` key and the local seat
session rule for previews (section 2f). Its soos dependencies are `soos-protocol`, `soos-push-protocol` and `soos-ring` (the
find-my-PC ring, a leaf crate with no soos dependency); no other crate depends on `soos-remote`.

## 2. Trust model (read this before exposing anything)

Every request is classified first. A **tailnet** request carries exactly one
`Tailscale-User-Login` header whose value is listed in `allowed_logins`. A **Funnel** request
carries exactly one `Tailscale-Funnel-Request: ?1` header and no identity; it is accepted only
when `allow_funnel = true` (section 2b). Both markers together, a repeated marker, any other
marker value, or neither marker is `403`. The identity header is trusted for two reasons, and
only while both hold:

1. **`tailscaled` sets it and strips any client-supplied copy.** It is absent for Funnel
   traffic (which carries the Funnel marker instead, also set by `tailscaled` after deleting
   any client copy) and for tagged (non-user) devices, which are therefore refused.
2. **The backend is a `0600` Unix socket in a `0700` directory owned by the session owner.**
   Only `tailscaled` (root) and the owner can connect to it, so a local process cannot inject a
   forged identity, and the owner forging their own login is no escalation.

Reason 1 was verified on **Tailscale 1.102.4** (ADR 2026-10-12 "soos-remote Security
Hardening"): run Tailscale 1.102.4 or later on this PC, for `tailscale serve` as for Funnel
(check the `Daemon:` line of `tailscale version --daemon`: the running `tailscaled` is what
strips the headers, and it can lag behind an upgraded client until it is restarted). The service
cannot detect the proxy version.

**Known gap: other local accounts (review finding RIDN-01, #601), refused since 2026-12-11.**
Reason 2 protects the socket, not the proxy in front of it. When `tailscaled` runs in its
default kernel (TUN) mode, `tailscale serve` (and `tailscale funnel`) also listens on this PC's
own Tailscale addresses, port 443, for connections opened on the PC itself, and stamps them with
the identity of the PC's owner: the login `scripts/setup.sh` writes into `allowed_logins`.
Before the fix any other local account, a service running under its own uid, a host-network
container or a compromised push sender could therefore reach every route the tailnet identity
alone opens: status, battery and offline history, the failed-password alerts and their
acknowledgement, the notification devices, remote lock and camera stop (unlock, the camera view
and passkey registration always needed a passkey assertion and, for registration, an
enrollment code). `tailscale serve` sets `X-Forwarded-For` to the source address of the
connection it proxies, and a connection opened on the PC itself comes from one of the PC's own
addresses. `soos-remote` now refuses, on every route and before anything else, a tailnet request
whose `X-Forwarded-For` is a loopback or unspecified address or one of the addresses of this
PC's interfaces (IPv4 and IPv6, Tailscale, LAN and container bridges alike): `403 forbidden`.
The interface list is read at request time with `getifaddrs` and kept for at most one second
(`SELF_ADDRESS_CACHE_MS`), so a renumbered node or a new address is covered without any list
written by setup; when the list cannot be read (or holds more than `MAX_SELF_ADDRESSES`
entries) a forwarded tailnet request is `503 unavailable` (fail closed). A repeated or malformed
`X-Forwarded-For` on the tailnet path is `403`. A request without the header is a direct client
of the `0600` socket, that is the owner, and is served as before. `X-Forwarded-For` still never
grants anything: it only refuses.

The second remedy of the review (GitHub #751) is the defence in depth should the address check
ever be bypassed: whenever `rp_id` is configured (every install made by `scripts/setup.sh`), the
state-changing tailnet routes need a web session, exactly as on Funnel: `POST /api/lock`,
`/api/alerts/ack`, `/api/push/subscribe`, `/api/push/unsubscribe`, `/api/push/test`,
`/api/camera/stop`, `/api/ring/stop` and `/api/intruder-alarm/arm` answer `403 login_required`
without one, after the self-origin refusal and before any other work. The web app then shows its
sign-in screen; the passkey login (`POST /api/auth/login/options` and `/verify`) and the logout
are served on the tailnet too, with the caller's own limiter key and challenge pool, and the
session cookie is the Funnel one (8 h absolute lifetime). The read routes (status, events,
alerts, notification devices, camera state, battery, offline history, passkeys, auth state)
stay open on the tailnet without signing in. One read is not: the history of locks and unlocks
(`GET /api/activity`, section 2s) says when you were at the PC, so it needs a web session. The routes that verify a fresh passkey per
action (unlock, lost mode, camera start, ring start, intruder disarm) or an enrollment code
(registration) are unchanged. Without `rp_id` no passkey and so no session can exist: those
routes keep their one-tap tailnet behaviour (the self-origin refusal still applies).
`GET /api/auth/state` on the tailnet adds `session_required` and `session`.
Keep checking `soos-remote push list` whenever in doubt. A `tailscaled` started with
`--tun=userspace-networking` has no such local listener.

Consequences:

- **Never** put any other reverse proxy in front of the socket, and never run
  `tailscale serve --http` (plain HTTP) for it, nor `tailscale funnel` on a port other than
  443: each one voids the model (forgeable headers, or an origin the passkeys are not bound
  to). `tailscale funnel` on port 443 is supported only together with `allow_funnel = true`
  and `rp_id` (section 2b); without them a Funnel request is `403 forbidden`.
- The **effective host** (`X-Forwarded-Host` as set by `tailscale serve`, or `Host` for a
  direct local client) must be a name from `allowed_hosts` (which defaults to `[rp_id]` when
  the key is absent and `rp_id` is set), or any valid `*.ts.net` name when the list is empty;
  anything else is `421 Misdirected Request`, which defeats DNS rebinding even if the socket
  were ever reached over plain HTTP. When `X-Forwarded-Host` is present the `Host` header
  (the proxy's backend name, `localhost` today) is not inspected at all.
- A proxied request (one carrying `X-Forwarded-Host`) must also carry exactly one
  `X-Forwarded-Proto: https`; anything else is `421`, so the `--http` ban above is enforced,
  not only documented. `tailscale serve` was observed (Tailscale 1.102.4, 2026-10-06) to
  overwrite a client-supplied `X-Forwarded-Host`, `X-Forwarded-Proto` and
  `Tailscale-User-Login` with the real values; these three are the only headers the checks
  rely on. `X-Forwarded-For` is read for Funnel requests only, and only to choose an
  anonymous rate-limit bucket (never an authorization input, never logged).
- `POST /api/lock` additionally needs `X-Soos-Action: lock` (a non-simple header a cross-origin
  page cannot send without a CORS preflight, which is never answered), `Sec-Fetch-Site` absent or
  `same-origin`, and `Origin` absent or equal to `https://<effective host>`.
- `POST /api/unlock` needs the same three CSRF conditions with `X-Soos-Action: unlock`; the lock
  route never accepts the unlock value and the unlock route never accepts `lock`.
- Every passkey route (`/api/auth/*`) additionally needs its own `X-Soos-Action` value and an
  `Origin` equal to `https://<rp_id>` (required, not optional).
- Every API read (`GET`/`HEAD` of `/api/status`, `/api/events`, `/api/auth/state`, `/api/alerts`,
  `/api/push`, `/api/camera`, `/api/camera/stream/<token>`, `/api/battery`, `/api/offline`,
  `/api/activity`, `/api/passkeys`) needs
  at most one `Sec-Fetch-Site`, equal to `same-origin` or `none`, on both paths; anything else
  (`same-site`, `cross-site`, an unknown or repeated value) is `403 forbidden`. `/api/events` also
  needs at most one `Sec-Fetch-Dest`, equal to `empty`, so a navigation or a download never holds
  an event-stream slot. The tailnet identity header is added to every request of a tailnet node,
  so without this rule any web page the owner visits could open the event stream as the owner
  and hold its slots (review RWEB-01, GitHub #615). The page and its assets stay reachable from a
  link; clients that send no fetch metadata (the Android app, Shortcuts, `curl`) are unaffected.
- Nothing about a request is logged: no identity, no `Host`, no path, no header value, no
  session id, no challenge, cookie, credential id, public key, user handle or enrollment code.
  Denials log their reason class only, at `debug`. The audit lines (target
  `soos_remote::audit`) carry fixed words only (GitHub #478): `path` is `tailnet` or `funnel`,
  `credential` is the 8-hex fingerprint that `soos-remote passkeys list` prints (the first
  digits of SHA-256 of the credential id, never the id):

  | Line | Level | Fields | When |
  |---|---|---|---|
  | `remote login accepted` | `info` | `path`, `credential` | an accepted Funnel login |
  | `passkey registered` | `info` | `path` (`tailnet`), `credential` | a stored registration |
  | `remote unlock requested` | `info` | `path`, `credential` | right before logind `UnlockSession` |
  | `remote unlock refused` | `warn` | `path` | a counted unlock refusal (`passkey_rejected`, `bad_request`) or a lockout `429`; at most one line per 5 s |
  | `remote unlock locked out` | `warn` | `path` | the failure that started an unlock lockout (once per lockout) |
  | `remote lock requested` | `info` | `path` | right before logind `LockSession` |
  | `camera view authorized` | `info` | `path`, `credential` | an accepted camera-start assertion |
  | `camera view started` | `info` | `path`, `credential` | the first frame of a view was written (the path and passkey of its camera start; GitHub #591) |
  | `camera view ended` | `info` | `path`, `credential` | a view that showed pixels ended (the same attribution as its `started` line) |
  | `passkey set changed` | `warn` | `added`, `removed` | the stored passkeys changed (section 8, "Passkey changes are reported") |
  | `web sessions revoked` | `warn` | `ended` | `soos-remote sessions revoke-all` ended that many live web sessions (section 2b) |

  The service's log filter is fixed in code at `info` and never reads `RUST_LOG`, so a
  variable inherited from the desktop session cannot silence these lines (nor raise the
  logging of dependencies); the user unit also carries `UnsetEnvironment=RUST_LOG`. Read them
  with `journalctl --user -u soos-remote`.

## 2a. Remote unlock (off by default, on after `scripts/setup.sh`)

`POST /api/unlock` asks systemd-logind to unlock the owner's local session (the same session
the lock picks: `Class=user`, `Remote=false`, on a seat, the active one first). logind emits its
`Unlock` signal; GNOME and Plasma close their lock screen, and on a sway-family desktop the
`swayidle` `unlock` hook of section 3 stops the locker, exactly as for the daemon's presence
auto-unlock. The service gains no right the owner's account does not already have: logind lets
a user unlock their own session.

It is **disabled by default**. Enable it in `remote.toml`, then restart the unit:

```toml
allow_unlock = true
```

```sh
systemctl --user restart soos-remote
```

Unlock also needs `rp_id` (section 2b) and at least one registered passkey: **every** unlock,
on the tailnet as over Funnel, carries a fresh passkey assertion with user verification over an
`unlock`-purpose challenge (`POST /api/auth/unlock/options`, 120 s, single use). Without a body
the answer is `403 {"result":"passkey_required"}`; an invalid, replayed or UV-less assertion is
`403 passkey_rejected`; without `rp_id` every unlock is `403 passkeys_not_configured`.

While it is disabled, `POST /api/unlock` answers `403 {"result":"unlock_disabled"}` without
reading the body or logind.

**Kill switch.** The global soos kill switch `/etc/soos/disabled` (`sudo touch
/etc/soos/disabled`) also stops remote unlock and the camera view at once, without a restart
(security review 2026-11-10, GitHub #637): while any entry exists at that path (a dangling
symlink included, and also when the path cannot be checked for another reason than "not
found"), `POST /api/auth/unlock/options` and `POST /api/unlock` answer `403 unlock_disabled`,
and the camera options, start and stream answer `403 camera_disabled` (a stream token issued
just before the flag is never redeemed). A camera view that is already running ends at its next
5 s check. The flag is checked on every request, before the body is read, and again right
before `UnlockSession`. Status, lock, alerts
and push keep working. The account checks of the presence auto-unlock (`pam_faillock`, account
and password expiry) are **not** applied to remote unlock: the service runs as the owner and
cannot read them (section 8). While the session is `Locked` the main button of the page is *Unlock the PC*. It
opens a sheet that says what an unlock does; its button asks for the passkey, and only then the request leaves
(section 2e).

**Security key modes** (GitHub #817, owner decision of 2026-12-19: "key required" means required
everywhere). With `[hwkey] mode = "key_only"` or `"key_and_face"` in the daemon's
`daemon.toml`, remote unlock is refused: the phone never touches the key. The service cannot
read `/etc/soos`, so right before `UnlockSession` (after the passkey assertion, the session
checks and the kill switch) it asks the daemon with one `RequestKind::RemoteUnlockPermit` request
on `/run/soos/daemon.sock` (the daemon peer must be root, the reply bound to the request and
fresh; connect bounded by 250 ms, the exchange by 500 ms). The daemon answers from the mode
alone (`soos_hwkey::KeyMode::allows_remote_unlock`: `off` and `fallback` permit, `key_only` and
`key_and_face` refuse). A refusal answers `403 {"result":"key_required"}` and the page shows
"Remote unlock is disabled while a security key is required on the PC"; no answer (the daemon
stopped, an older daemon, a timeout) answers `503 unavailable` (fail closed). Neither reaches
logind nor uses up the 2 s unlock interval. The daemon is asked only for an authenticated request,
so an anonymous caller never learns the mode. Lock, status and every other route are
unchanged.

**Rate limit shared with the proximity tap unlock** (GitHub #684, owner decision of 2026-12-23,
option A; `Docs/PROXIMITY_TAP_UNLOCK.md` section 2, "Rate limit"). The service asks with
`RequestKind::RemoteUnlockGate` in place of `RemoteUnlockPermit` (`Docs/IPC_PROTOCOL.md` section
19). With `[proximity] tap_unlock = true` in the daemon, the 2 s interval between two unlocks of
the account is shared with the tap path, and a tap lockout (5 suspicious phone answers, 5 minutes)
also refuses the remote unlock: both answer `429 {"result":"rate_limited"}`, the answer of the
service's own 2 s interval and of the per-caller lockout, and neither reaches logind, uses up the
service's own interval or counts as a failure of the caller. A tap lockout also writes the
`remote unlock refused` audit line. The caller's own failures stay with the caller (GitHub #584,
#607) and never reach the daemon, so no tailnet login or web session can switch the tap unlock
off. With `tap_unlock = false` the remote unlock is unchanged. With a daemon older than this kind
(it closes the connection unanswered) the service asks once with `RemoteUnlockPermit`, as before. The daemon decides; the check is cooperative: it covers the phone path through the companion, not the owner's account; code running as the owner (a compromised `soos-remote` included) can still call logind `UnlockSession` directly, as it always could.

**Accepted risk** (owner decisions, ADR 2026-10-06 "Remote Unlock" as amended by the Funnel and
passkey ADR): an unlock needs the owner's passkey and its user verification (Face ID, fingerprint or screen lock)
on every request; the Tailscale identity alone (tailnet) or a web session alone (Funnel) is no
longer enough. Whoever can pass the user verification on a device holding the passkey (or the device passcode
fallback the platform offers) can unlock the PC (with `device_bound_actions = ["unlock"]`, only
a device-bound credential counts, so a synced passkey stolen through its cloud account cannot;
section 2r), and the PC stays unlocked until it locks again
by itself (no automatic re-lock). Residual risks also accepted: a distributed attacker can keep
the anonymous Funnel capacity busy and delay a Funnel **login** (the tailnet path and a
signed-in owner keep their own capacity and limiters: the unlock failure limiter and the
pending unlock challenges are counted per web session since GitHub #607, so a stolen session
cannot use up the owner's); a process running as the owner's uid can
reach the socket directly, read a pending enrollment code, run `soos-remote enroll-code` itself
or write `remote-passkeys.json` directly, and so add a passkey of its own. That is more than
calling logind on its own session: the passkey **outlives** the process and a password change
(security review 2026-11-10, #569, #585). The service therefore reports every change of the
stored passkeys (a `warn` audit line and a push notice to every subscribed device; section 8,
"Passkey changes are reported") and lists them in the web app; a step-up for `enroll-code`
was not added, because code of the owner's uid can write the store and the code file directly
(the structural fix is a dedicated service uid, a follow-up of #585).

**Revoking remote unlock.** To revoke the capability at once, follow these steps in order. The
first one always works, on the tailnet and over Funnel:

1. Remove the passkey: `soos-remote passkeys list` shows each passkey with its registration time
   and fingerprint, `soos-remote passkeys remove N` removes one. Remove every passkey you are not
   sure about (when in doubt, all of them; you can register again later). Unlock and the camera
   view need an assertion of a registered passkey, so they stop at once, and the Funnel sessions
   that passkey opened end at their next request or keep-alive.
2. Refuse at once, without a restart (optional, needs root): `sudo touch /etc/soos/disabled`.
   The kill switch refuses remote unlock and the camera view on both paths (a running view ends
   within 5 s), but it also turns off face PAM and presence auto-unlock for every user, and
   status, lock, alerts and push keep working (section 2l). Delete the file once the next step
   is done.
3. Turn the capability off: set `allow_unlock = false`, and `allow_funnel = false` to close the
   Internet path (with `camera_view_funnel = false`, which depends on it, or the service refuses
   the file), then
   `systemctl --user restart soos-remote`; or stop the companion altogether with
   `systemctl --user disable --now soos-remote`.
4. Remove the notification devices: none of these steps removes a notification device that the
   revoked phone or identity added (section 2d). List them with `soos-remote push list`, remove an
   unknown one with `soos-remote push remove N`, or all of them with `soos-remote push reset`
   (review finding PTSN-02, #583).

Removing the phone from the tailnet in the Tailscale admin console does not affect Funnel: a
Funnel request never looks at tailnet membership or `allowed_logins`, so a phone that holds the
passkey keeps signing in over mobile data. It only ends that phone's tailnet access (status,
events, lock). Editing `allowed_logins` is not a revocation either, since it governs tailnet
callers only (removing the only login makes the service refuse to start, which stops everything
by accident, not by design). A lost or stolen phone, a compromised passkey account and a lost PC
are covered in section 2l.

## 2b. Internet access through Tailscale Funnel, and passkeys

Owner decision (ADR 2026-10-06): reach the PC from the phone without a permanent VPN and
without any paid service, through **Tailscale Funnel** on the node's own `*.ts.net` name,
**port 443** only. Authentication is in-house: WebAuthn passkeys (user verification required:
Face ID, fingerprint or screen lock), verified by `soos-remote` itself.

**Funnel is optional.** The code default and the manual install stay **tailnet-only**
(`tailscale serve`, the phone connected to the tailnet with the Tailscale VPN). The one-command
`scripts/setup.sh` turns Funnel on (ADR 2026-10-15 "Setup User Phase: Phone Companion Profile With
Default-On Features" item (3)), except behind an installed `tailscaled` older than 1.102.4 or
whose version it cannot read: a new configuration then gets `allow_funnel = false` until you upgrade
Tailscale and re-run setup with `--funnel on`; an existing `allow_funnel = true` is kept (ADR
2026-12-04, GitHub #628). With `allow_funnel` absent or `false` every Funnel request is `403`, and the passkeys still protect
every unlock (section 2a). Enable Funnel only if you accept the extra public exposure described
under *Accepted risk* below. Other public exposure paths (for example Cloudflare Tunnel or
Cloudflare Access) are not covered by this page or by the ADR.

**Prerequisites for Funnel** (tailnet admin console, owner actions): Tailscale **1.102.4 or later**
on this PC (the release whose stripping of client-supplied `Tailscale-User-Login` and
`Tailscale-Funnel-Request` headers was verified; an older `tailscaled` might forward a forged
identity header from an internet client, which the service would then treat as a tailnet
caller; check the `Daemon:` line of `tailscale version --daemon`), MagicDNS and HTTPS certificates enabled for the tailnet, and the `funnel` node attribute granted
to this PC in the tailnet policy file, for example

```jsonc
"nodeAttrs": [{"target": ["autogroup:member"], "attr": ["funnel"]}]
```

(narrow the target to your own user or the PC if your policy allows it). Funnel is refused while
*shields up* is on, works on the free Personal plan, and needs no domain of your own.

Configuration (`remote.toml`, then restart the unit):

```toml
rp_id = "<pc>.<tailnet>.ts.net"   # the full node name, never the bare tailnet name
allow_funnel = true               # code default false keeps Funnel requests at 403; scripts/setup.sh writes true
allow_unlock = true               # optional, section 2a
```

1. **Register the phone's passkey over the tailnet** (VPN on). On the PC run
   `soos-remote enroll-code`: it prints a one-time code (10 symbols, valid 5 minutes, single
   use, 3 wrong attempts delete it) and stores only its hash in the `0700` socket directory.
   Open `https://<pc>.<tailnet>.ts.net`, type the code under *Add a passkey* and confirm with
   the phone's user verification (Face ID, fingerprint or screen lock). Registration is impossible from the internet: the register routes answer `403` on
   the Funnel path, and need an allowed Tailscale identity **and** the local code.

   **One QR code instead of typing** (`soos-remote phone`, GitHub #735 PR 3, ADR 2026-12-11
   "Android App as a Trusted Web Activity Shell With a One-QR Install"). On the PC run
   `soos-remote phone`: it issues a fresh code through the same path as `enroll-code` (same
   generator, same `enroll-code` file, `0600`, 5 minutes, single use, 3 wrong attempts) and
   prints, once, on stdout:

   - one QR code of `https://<rp_id>/#enroll=<code>` in UTF-8 half blocks (light modules drawn,
     4-module quiet zone, error correction Medium; about 41 columns for a usual host name);
   - the same URL as text, for a phone without a camera scanner;
   - one line: scan with the phone camera while the phone is on the tailnet, create the passkey
     right away, then tap *Open in the soos app*.

   The web page pre-fills the code from the fragment and drops it from the address bar. The
   code never reaches a log line. Without `rp_id` the command prints one line on stderr, writes
   no code and exits `2`. Each run replaces the previous code.

   | Command | Prints | Exit |
   |---|---|---|
   | `soos-remote enroll-code` | the code as `XXXXX-XXXXX` and where to type it | `0`; `78` without `rp_id` |
   | `soos-remote phone` | the pairing QR code, its URL and one instruction line | `0`; `2` without `rp_id` |
   | `soos-remote check-config` | `soos-remote-config: accepted` or `soos-remote-config: refused`, for the file of `--config`: the rules of the start, no store, no socket, no network (the reason goes to the log, without a value) | `0`; `78` when refused |
2. **Publish the socket on the internet** (owner action; neither the installer nor any
   agent runs `tailscale`):

   ```sh
   tailscale serve status         # first: what this node already serves
   tailscale funnel --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock
   tailscale funnel status        # must list only `/` proxy unix:<that socket> on https://<pc>.<tailnet>.ts.net (port 443)
   ```

   Funnel publishes every handler on port 443 of this node, not only the companion: Tailscale
   allows Funnel per host and port, not per path, so another handler served on port 443 (for
   example `tailscale serve --set-path /admin ...`) becomes reachable from the Internet too, and
   the handler at `/` is replaced by the companion. Move any other port-443 handler to another
   port before you run the command; `tailscale funnel status` must then list only `/` proxy unix:
   followed by the companion socket. `scripts/setup.sh` and `scripts/install_remote.sh` print
   the same check before their Funnel command (security review 2026-11-10, GitHub #480 SETB-03).
   With Funnel on, whoever holds a passkey of this PC (for example a stolen phone that passes its
   screen lock) can sign in from the Internet, see the lock state and lock the PC, and also unlock
   it when `allow_unlock = true` and open the live camera when `camera_view_funnel = true`; setup
   prints that list before the command.

   The public DNS name can take up to 10 minutes to resolve after the first activation. Tailnet
   clients (VPN on) keep reaching the same address directly and keep their Tailscale identity.
   To stop the public exposure: `tailscale funnel --https=443 off`, then, if
   `tailscale serve status` no longer lists the socket, restore the tailnet-only handler with
   `tailscale serve --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock`; or set
   `allow_funnel = false` and restart the unit (Funnel requests are then `403`). Only the
   Tailscale command removes the public listener: with `allow_funnel = false` (the soos desktop app
   Internet access switch writes exactly that) the node name stays published and `soos-remote`
   still reads and parses each request head and checks its Host before refusing it with `403`
   (accepted residual, security review 2026-11-10, GitHub #480 GUI-03; the soos desktop app tour shows the
   command when Internet access is off).
3. With the VPN off, open the same address in the browser or the installed web app: *Sign in
   with your passkey* creates a web session (cookie `__Host-soos_session`, `Secure`, `HttpOnly`,
   `SameSite=Strict`, 15 min idle, 8 h at most, both counted in wall time including suspend
   (GitHub #610), at most 4 sessions, stored on the PC only as a hash; the integration tests pin
   this session clock to their paused clock with the test-only hook
   `ServerState::with_session_clock`, never used by the service, GitHub #769). When the 4 sessions are taken, a new sign-in with a passkey takes over the least
   recently used session of that same passkey that has been idle for at least a minute
   (`WEB_SESSION_EVICT_IDLE_MS` = 60 000 ms in `crates/companion-credentials/src/lib.rs`): a session whose
   cookie was lost (the Android app keeps it in memory only, and a killed app process cannot sign
   out) no longer locks the owner out for 15 minutes. A session of another passkey, or one used
   within the last minute, is never taken over; the refusal is then `429 too_many_sessions`
   ("Too many signed-in devices, wait a minute and retry"; review XDOS-02, GitHub #641). Status, events and lock then work as on the tailnet; unlock asks for the passkey again.
   Sign-in names no credential (discoverable passkey, so the phone may offer a picker); the
   unlock and camera-start ceremonies, which already need a session or an allowed tailnet
   identity, name the registered passkeys (`allow_credentials`) so the phone goes straight to its
   biometric prompt (section 2h).

Rules on the Funnel path (requests carrying `Tailscale-Funnel-Request: ?1`):

- the effective host must be exactly `rp_id` (`421` otherwise);
- without a valid session only the page, its assets, `GET /api/auth/state`, the login ceremony
  and `POST /api/auth/logout` are reachable; status, events, lock and unlock answer
  `403 {"result":"login_required"}`; the register routes answer `403 forbidden`;
- limits: 10 challenges per minute and 5 failures per 5 minutes per limiter key (each allowed tailnet login,
  each Funnel web session, each anonymous client address; review finding PTSN-03, #584: a second
  allowed login cannot lock the owner's login out, and each allowed login has its own 4 pending
  unlock and 4 pending camera challenges; devices that share one login share its key), at most 8 of the 16 connections for
  Funnel, 4 of them anonymous and at most 2 of those from one client address
  (`MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT`), 2 anonymous request bodies, 2 Funnel event
  streams (`MAX_FUNNEL_SSE_STREAMS`, a cap of their own: they never take one of the 4 tailnet
  streams); a refused request is `503 busy` and never counts as a failure;
- malformed register bodies have a register bucket of their own: on the tailnet, a malformed
  `POST /api/auth/register/options` or `/api/auth/register/verify` body counts on the caller's
  register bucket (5 per 5 minutes), which refuses only that login's register routes with
  `429 rate_limited`; it never locks the owner's unlock or camera view (owner decision on #584).
  The register routes still honour the caller's unlock lockout. Accepted residuals (#584): devices
  that share one login share its keys and pools until a trustworthy per-node signal exists (#601);
  three wrong enrollment codes from any allowed login remove the shared code file (fail-closed: the
  owner issues a new code); there is no local command to reset the limiter (it ends with its
  window);
- a response to a caller without a session releases its Funnel and anonymous slots as soon as it
  is written and closes within 100 ms, so one Internet client that never reads or closes its
  responses cannot keep the owner's sign-in out (review RHTTP-01, GitHub #600);
- one web session cannot lock or exhaust another: the limiter key is per session and exists only
  while that session does, and the Funnel unlock and camera-view challenges are counted per
  session (at most 4 pending each, `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` = 16 and
  `MAX_PENDING_FUNNEL_CAMERA_CHALLENGES` = 16 in total, refused without eviction when full;
  GitHub #607, review RWAN-01, GitHub #614). A stolen session cookie can fill only its own
  share and so can no longer delay the owner's unlock or camera view; it still reads the status
  and locks the PC until its session expires (8 h at most), the passkey that opened it is
  removed, or you run `soos-remote sessions revoke-all`;
- removing a passkey (`soos-remote passkeys remove N`) ends the sessions it opened at their next
  request or keep-alive;
- `soos-remote sessions revoke-all` (on the PC, as yourself) ends **every** Funnel web session at
  its next request or keep-alive, and keeps every registered passkey: the phone simply signs in
  again with its passkey (GitHub #749). It writes a request file, `sessions-revoke` (`0600`), in
  the `0700` socket directory next to `enroll-code`; the running service removes it before it
  validates any session, and a service that was stopped consumes it at its next start. There is
  no HTTP route for it. The journal gets one `WARN web sessions revoked ended=<n>` line with the
  number of sessions ended (never a token, cookie, passkey or address). If something other than
  a file sits at that name and cannot be removed, every session ends at every request until you
  remove it (fail closed);
- **Sign out** also turns off this phone's notifications (review finding RWEB-02, #616): before
  ending the session the page asks the PC to forget this browser's endpoint (the request of
  *Turn off*, under Notifications) and drops the browser's push subscription in the background; both are
  best effort and the session ends in every case. Sign out never starts a service worker
  registration: it reuses the one already made, or looks up an existing one, so a registration
  that never settles cannot hold the logout back. Turn the notifications on again after the next
  sign-in to keep receiving them. A phone that is already gone is removed on the PC with
  `soos-remote push remove N`.
- **Automatic passkey prompt** (GitHub #893, owner decisions of 2026-12-20): the sign-in screen
  opens the passkey prompt by itself, so the owner does not have to tap *Sign in with passkey*
  first. It does so once on a fresh page load that lands on the sign-in screen (the Android
  app's cold start is one), and once when a session ends while the app is open ("Your session
  ended, please sign in again"), but only on a visible page (`document.visibilityState ===
  "visible"`): a hidden page prompts once when it becomes visible. Sign out never prompts by
  itself, and no session end prompts after it until the next successful sign-in; a reload after
  Sign out is a fresh load and prompts again (the page keeps no storage). A page landing on an
  `#enroll=` pairing link never prompts (that phone has no passkey yet), and showing the sign-in
  screen again (coming back to the page) is not a new trigger: there is at most one automatic
  attempt per trigger and never a loop. A session that ends less than 60 s
  (`AUTO_SIGN_IN_REPEAT_MS`) after an automatic sign-in opened it prompts no more, so a session
  refused right away cannot chain prompts. Each sign-in request (challenge, verification) is
  bounded to 15 s (`LOGIN_REQUEST_TIMEOUT_MS`, then "The PC did not answer in time"), so a
  stalled request never leaves the button disabled. The button stays, for a retry. Chromium
  refuses a prompt on a page without focus, so a prompt on return to a page may fall back to the
  button. A browser that refuses a prompt without a tap and an owner who cancels it both answer
  `NotAllowedError`, which the page cannot tell apart, so an automatic attempt that ends with
  it shows no error: the screen keeps its own line and the button. Every other failure shows
  the usual fixed sentence, and a tap on the button keeps today's feedback. The ceremony is the
  button's: same `/api/auth/login/options` challenge, `userVerification: "required"`, no
  credential named, same server checks. Without WebAuthn nothing is requested and the screen is
  unchanged.

Passkey management on the PC: `soos-remote passkeys list` first names the files it read
(`Configuration: <remote.toml>`, then `Passkey store: <path>`), then prints, per passkey, its
number, its registration time, its backup state and an 8-hex fingerprint (never the credential
id). Without a store it prints `Passkey store not found at <path>.` instead of
"No passkey registered.": compare that path with the `credentials_path` of the `configuration
loaded` line in `journalctl --user -u soos-remote` before concluding there is nothing to revoke
(GitHub #533). `soos-remote passkeys remove N` removes one; its "no such passkey" error names
the store it looked at. The store is
`<directory of remote.toml>/remote-passkeys.json` (`credentials_path` overrides it), mode `0600`,
at most 4 passkeys, written atomically under a lock. Every subcommand refuses root.
A stored sign counter never goes down: two concurrent assertions of one device-bound passkey
re-check the counter under the store lock, so the higher value is kept.

The service reads and writes this store synchronously on its single-threaded runtime. This is an
accepted, bounded stall: each Funnel request re-reads at most 16 KiB of the local file (parsed
again only when it changed), and a write (registration, removal, counter change of a device-bound
passkey) is one small atomic write waited for at most 500 ms on the lock.

## 2c. Failed-password alerts (off by default, on after `scripts/setup.sh`)

When someone types a wrong password on the PC (lock screen, `sudo`, GDM or console login, any
other local PAM password check), the tab **Activity** answers first ("3 wrong passwords", when the last one was and
where, and whether the PC is locked now), shows the attempts in the thread of the day, and offers *It was me*. The
number not looked at yet is also on the tab and on the last tile of **PC**. The phone sees it on the tailnet and over a Funnel session; an anonymous
Funnel visitor never does. Live attempts of the `lock_screen` class also feed the intruder alarm
when it is on and armed (section "Intruder alarm (`intruder_alarm`)", GitHub #743); the page and
the push alerts are unchanged.

**What is shown, and what never is.** Each history row carries only the time, the source class
(`lock_screen`, `sudo`, `login`, `other`), the account class ("your account", "root", "another
account"), the kind (wrong password, or an attempt while `pam_faillock` had locked the account)
and a count. It is **never the typed password**, nor any part, length or hash of it: no journal
line contains it (`unix_chkpwd` and `pam_unix` never log it), and soos does not add any PAM
component to capture it (`AGENTS.md`). The user-name field of a journal line can hold text typed
into a user-name box (a password typed at GDM by mistake), so it is reduced at once to the three
account classes and dropped: no user name, uid, service name, program path, journal cursor or
raw log line reaches the page, an event or a log.

**Setup** (nothing is read until you enable it):

1. The service account must be able to read the **system** journal: be a member of `wheel`,
   `adm` or `systemd-journal` (check with `id -nG`). A new group membership takes effect only in
   a new user-manager session (log out and in, or reboot); restarting the service is not enough.
   Without it the page says "Password alerts unavailable: the account cannot read the system
   journal", never "no attempts".
2. In `remote.toml`:

   ```toml
   password_alerts = true
   # Mandatory when the lock screen is not one of /usr/bin/{swaylock,hyprlock,gtklock,waylock}:
   lock_screen_programs = ["/home/<you>/.local/bin/swaylock-plugin"]
   ```

   `lock_screen_programs` lists at most 4 absolute paths of the lock-screen programs whose own
   `pam_unix` lines are trusted. On a host whose locker lives outside `/usr/bin` (for example the
   driftwm `swaylock-plugin` in `~/.local/bin`) this key is **mandatory**: when none of the
   configured paths exists the page shows "Lock screen not monitored — see setup" and lock-screen
   attempts are not counted (sudo, login and the other sources still are). A symlink (such as
   `~/.local/bin/swaylock-plugin` pointing to a build output), a usr-merge alias such as
   `/bin/swaylock`, or a path with `//` or `/./` is resolved to the real file, because journald
   records the resolved program path. The list is resolved at each follower start and
   **re-resolved every 10 s** while the service runs (10 to 12 s in practice: the check runs at
   the next journal line or idle tick), so a symlink re-pointed later is followed without a
   restart (#743). Each entry remembers its last 3 resolved targets (the current one included):
   a locker still running an older binary stays trusted until that file is removed (for example
   by garbage collection) or 3 newer targets have been seen. "Monitored" means that a configured
   path, or the file it **currently** resolves to, is a regular file (security review 2026-11-10,
   #590); a remembered older target keeps its trust but never makes the lock screen
   "monitored".
3. `systemctl --user restart soos-remote` (done by you; the unit file itself is unchanged).

**NixOS.** `journalctl` is at `/run/current-system/sw/bin/journalctl`, which the service finds
on its own (see "How it works"). A locker run from the Nix store changes path at every upgrade,
so name it through the module option `services.soos.remote.lockScreenPrograms`, which exposes a
stable root-owned symbolic link `/etc/soos/lock-screen/<name>` into the store (updated by every
rebuild; names `[a-z0-9][a-z0-9-]{0,31}`; the target should be a store path). For a quickshell
locker:

```nix
services.soos.remote.lockScreenPrograms.quickshell =
  "${<the quickshell package your locker runs>}/bin/.quickshell-wrapped";
```

```toml
# remote.toml
password_alerts = true
lock_screen_programs = ["/etc/soos/lock-screen/quickshell"]
```

The path resolves `/etc/soos/lock-screen/quickshell` → `/etc/static/…` → `/nix/store/…`, which is
what journald records as `_EXE`. After a `nixos-rebuild` that upgrades the locker, the new store
path is trusted within about 10 s; neither `soos-remote` nor the locker needs a restart.

**How it works.** The service spawns a fixed `journalctl` (`/usr/bin/journalctl` or
`/run/current-system/sw/bin/journalctl`, the first one that is a root-owned regular file without
group or other write bits, with an execute bit; never a `PATH` lookup or a configured path,
#743) as `journalctl --follow --output=json` with a fixed
field list and the match
`SYSLOG_FACILITY=10 _UID=0 + SYSLOG_FACILITY=10 _UID=<your uid> + SYSLOG_FACILITY=10 _EXE=/usr/bin/su`
(environment cleared, no shell, killed with the service): only authpriv lines of root, of your
account and of the setuid `su` are read, so another account cannot slow the reader down with
its own log lines (security review 2026-11-10, #588). It first probes that a root-owned journal
entry is visible (2 s bound); the view is `starting` while the last 24 hours are replayed and
becomes `active` once caught up. When the reader falls more than 60 s behind the journal (a
flood of log lines), the view returns to `starting` and the page says
"Password alerts catching up with the system journal" until it reads a line at most 30 s old, or the journal goes quiet
for 2 s. A stopped
reader restarts with a 1 s → 60 s backoff and resumes after the last cursor. One attempt is
counted per real password check (`unix_chkpwd`), merged with the `pam_unix` failure line of the
same attempt; attempts refused while `pam_faillock` locked the account are counted separately.
Trust comes only from journald-set fields (`_UID`, `_EXE`, `_COMM`, `_TRANSPORT`): root-side
lines, the setuid `sudo`/`su`, and the configured lock-screen programs; lines of other programs
of yours (for example test binaries that write real `pam_unix(swaylock:auth)` lines) are
ignored. Lines of other accounts are ignored too, with one exception (#564): another account
running `su` keeps its own uid while `su` checks the password of the account it switches to, so
a failed `su <you>` or `su -` (root) by another local account is reported (source "other",
account "your account" or "root"); its `su` attempts on any other account, and its own `sudo`
typos, are not. With `Defaults rootpw` or `targetpw` in sudoers, a `sudo` prompt of another
account that asks for root's or your password is not reported.

**Routes.** `GET /api/alerts` returns the view (`state` `disabled`/`starting`/`active`/
`unavailable`, `reason`, `epoch`, `lock_screen`, the unacknowledged counts, the last attempt
time and source, `through`, `history`, `acknowledged`). `POST /api/alerts/ack` has no body and needs
`X-Soos-Action: alerts-ack` plus exactly one `X-Soos-Alerts-Epoch` and one
`X-Soos-Alerts-Through` header naming the view the page displayed; it acknowledges exactly the
attempts of that view. A view from before a service restart is refused with `409 stale_view`
(the page then shows the fresh view, and you acknowledge again after reading it). One
acknowledgement per second (`429`). The event stream adds `event: alerts` (at most one per
second). Only the acknowledgement marker is stored, in `remote-alerts.json` (`0600`, next to the
passkey store); the history itself is rebuilt from the journal at each start.

**"It was me" (the acknowledgement) moves the entries to an "Acknowledged" list for 24 hours (#563).** A successful
acknowledgement removes the acknowledged entries from `history` and from the unacknowledged
counts at once (the `200` body, `GET /api/alerts` and the next `event: alerts`), and lists them
unchanged in `acknowledged` (newest first, at most 32, same fields as `history`). The page (and
the Android app, which shows the web page) keeps them in the thread of the day, marked "Seen". An entry leaves that list 24 hours after its newest attempt. The rule is the same
for every acknowledgement, over the tailnet or a Funnel session: an acknowledgement can never
erase the evidence, so whoever acknowledges with a stolen session cookie only moves the attempts
to the list the owner still sees. After a service restart, an attempt replayed from the journal
whose time is at or before the stored marker is not unacknowledged again: it is listed in
`acknowledged` (the journal replay covers the same 24 hours); only newer attempts appear in
`history`. The marker is
never later than the current time when it is written, and a stored marker later than the
service start (written while the PC clock ran ahead) is ignored as invalid, so every replayed
attempt is shown again (#589). An entry that
grew after the page displayed it (a new attempt merged into it) is kept as a whole with its new
count, and a list that was just cleared may flash back for under a second when an event
serialised just before the acknowledgement arrives (the next event corrects it). The residuals
all err towards showing **more** alerts, never fewer: when an older attempt was still
unacknowledged (or a lock-screen check still pending) at the last marker write, the marker stays
below it and acknowledged attempts above the marker are shown again after a restart; when
`remote-alerts.json` cannot be written, the entries disappear at once but reappear after a
restart; when more than 32 entries arrived between the displayed view and the acknowledgement,
the evicted attempts stay counted in the totals (counts only) until the next acknowledgement.
Push notifications are not affected: an acknowledgement neither cancels nor resends one.

**The system journal is never modified: journal entries are never deleted.** `journald` cannot
delete a single entry, and the only removal tools (`journalctl --vacuum-*`, `--rotate`, deleting
journal files) are root-only, act on whole files and would destroy unrelated logs together with
the evidence of the very intrusion attempts the page reports. *It was me* only stops the page
from counting what you have seen; the raw history stays available to root through `journalctl`.

**Limits.** Any process running as you can write log lines that look like lock-screen failures,
so it can create **false alerts** (and, while it keeps doing so, hide the 2nd and later
lock-screen attempts that only `unix_chkpwd` logs); root-side attempts (`sudo`, login, polkit)
and the first failure of each lock-screen prompt are still counted. Such a process already runs
as you. Section 8 lists the other residual limitations.

## 2d. Push notifications (off by default, on after `scripts/setup.sh`)

With `push_notifications = true` the phone is told about failed passwords on the PC **even
when the app is closed**: a standard Web Push notification to the phone web app: the
home-screen web app on iPhone (iOS/iPadOS 16.4 or later; Safari tabs cannot receive push) or a
supporting browser on Android (Chrome, Samsung Internet, Firefox; see section 2h). The push
service is Apple's (`web.push.apple.com`) on iPhone, Google's (`fcm.googleapis.com`) for Chrome
and Samsung Internet, and Mozilla's (`updates.push.services.mozilla.com`) for Firefox. It is the same information as
section 2c, sent at most once per burst: "3 wrong passwords — lock screen, your account".

**What a notification carries, and what never.** Only the source class (lock screen, sudo,
login, other), the account class (your account, root, another account), the kind (wrong
password, or attempt while locked out) and counts — **never the typed password**, nor any
part, length or hash of it (no journal line contains it, and soos never captures it). With
`push_previews = "generic"` the visible text is only "Security alert on your PC — Open soos for
details". A notification is readable on the **locked** iPhone unless you set *Settings →
Notifications → Show Previews → When Unlocked* (or choose `push_previews = "generic"`) (Android:
section 2h). The message is end-to-end encrypted (RFC 8291) and zero-padded to one fixed length
(RFC 8188 section 2: every body is 1127 bytes, whatever the source, account, counts or kind,
GitHub #602), so its size tells nothing about its content. The push service (Apple, Google or
Mozilla) never sees the content, but it does see the delivery metadata of every message: its
time, its size (always the same), the `Topic` header (an opaque per-install `Topic` per message
kind: 24 hex digits derived from the VAPID private key with HKDF-SHA-256, so the operator cannot
tell an alert from a back-online, activity or test message by its topic, only that the same PC
sent messages of up to four recurring kinds, and their timing; GitHub #602), the `Urgency` and `TTL` headers, the VAPID `sub` claim and the VAPID
public key `k` of the `Authorization` header (signed, not encrypted), and the PC's public
address. The VAPID `sub` defaults to `https://<rp_id>`, the Funnel host name that names the PC
and the tailnet (already public through Certificate Transparency, but then tied to your push
account); set `vapid_subject = "mailto:<an address that does not identify you>"` to hide it.
The page stays the source of truth: push delivery is best effort.

**Late and repeated notifications (GitHub #568, ADR 2026-12-12 "Web Push Freshness: Event Time
in the Visible Text and a Worker Check for Late Notifications").** RFC 8291 encryption stops the
push service from reading or changing a message, not from delivering a stored one again later.
So every alert summary and back-online notice ends its visible text, in both preview modes, with
the time of the event in UTC ("3 wrong passwords — lock screen, your account · 2026-12-12 14:03
UTC"; "Offline for 12 min (network lost) · 2026-12-12 14:03 UTC", the time the PC came back);
the companion has no time-zone database, so the time is UTC, not your local hour. A notification
whose time is far older than the moment it arrives is a late or replayed one. The message also
carries that time as `notification.timestamp` (shown by browsers that display it) and as
`notification.data` `{"t": <ms>}` (the only time the service worker checks, because Safari's
declarative parser drops `timestamp` and keeps `data`), its tag (`soos-alerts`, `soos-online`,
`soos-activity`, `soos-test`) as `notification.tag`, and `"mutable": true`: a browser that
displays Declarative Web Push itself (Safari) then still hands it to the service worker, and
keeps the server-rendered text as the fallback when the worker does not run. The worker shows an
alert summary or a back-online notice whose `data.t` time is missing, invalid or older than the 12-hour
TTL plus one hour of slack (`PUSH_FRESHNESS_SLACK_MS`, for the send delay and the clock
difference between PC and phone) by the phone's clock as "soos — Late or repeated notification —
open soos for current alerts", under its own tag `soos-late`, so it never replaces a current
alert. Activity notices and the test notification carry no time and are shown as sent. All of
this stays inside the fixed 1127-byte body.

**Sequence numbers and delivery receipts (GitHub #568 follow-ups).** Every message also carries,
in `notification.data` next to `t`, a sequence number `s` and a receipt tag `r`:

- `s` grows strictly for each subscription and is never below the send time in Unix
  milliseconds, so a new subscription, a renewed one and a store re-created by
  `soos-remote push reset` all start above any number the phone has seen, as long as the PC
  clock has not stepped back: after a backward step, such a subscription's messages show as
  "Late or repeated notification" until the PC clock passes the remembered number again (or the
  companion's site data is cleared on the phone). This fails closed, and an existing
  subscription's numbers keep growing across any clock step. It is written to the
  `0600` push store (`remote-push.json`, member `seq` of each subscription, one atomic write)
  before the message is built, so no number is sent twice, even across a restart. It never
  exceeds `MAX_PUSH_SEQUENCE` (2^53 − 1, the largest integer the worker compares exactly); a
  subscription at that bound is not sent to any more.
- The service worker keeps the highest number it has seen in IndexedDB: one database
  `soos-push`, one store, one integer under one key, never a message text, a time or a tag. A
  message whose number is not above it is shown as "Late or repeated notification", like a late
  one; the read, the comparison and the write are one transaction. When IndexedDB cannot be used
  (a private window, for example), the time check alone decides. A message sent before this
  version has no number and is checked by its time only; a present but invalid number or tag is
  late.
- `r` is HMAC-SHA-256 of a per-store `receipt_key` (32 random bytes in the same `0600` store,
  drawn with the first stamped message, renewed by `push reset`) over the endpoint and `s`,
  truncated to 16 bytes (22 base64url characters). Only the phone that decrypts the message
  learns it. After it shows a current message, the worker sends one bounded
  `POST /api/push/receipt` (`X-Soos-Action: push-receipt`, body `{"s":…,"r":"…"}`, at most
  128 bytes, same origin, 10 s timeout, no retry; a failure is silent). The PC accepts a tag
  only for a number it issued to that subscription, and the tag only marks that message
  delivered: it is no session and opens no other route (no unlock, lock, camera or status). The
  route is never public on the Funnel: over the Funnel it needs a web session like every other
  route; on the tailnet it needs no web session, the tag being its proof. At most 120 requests,
  valid or not, are read per minute, and a declared length above 128 bytes is refused before
  the body is read; each device then records at most 12 valid receipts per minute. Invalid
  bodies never spend a device's budget (`429 rate_limited` beyond either limit). Tags and
  bodies are never logged.

"Delivered" (`last_delivery`) on the PC still means that the push service accepted the message.
The phone's receipt is shown apart: `GET /api/push` gains `receipt` (`{"unix_ms", "current"}`,
the PC time of the newest receipt and whether every device confirmed its newest accepted
message) once a receipt arrived since the service started, and the page says
"Delivered to the phone at …" (several devices: "Every device confirmed the last notification, latest at …"), or
"…; not yet confirmed by the phone (last delivered to the phone at …)" while a newer message is
unconfirmed. Without any receipt it keeps "The push service accepted the last notification; the
phone does not confirm receipt": a phone whose worker never runs (Safari showing the declarative
message itself), or one on the Funnel without a web session, sends none. A dropped notification
leaves no trace on the PC; the alerts and offline history of the page stay the reference.

**When.** Only attempts made while the service runs (not the 24 h replay at start): until the
reader has caught up with the journal once, an attempt is sent only when it is at most 300 s old
when read; after that, an attempt read late (a reader slowed down by a flood of log lines) is
still sent, with its real time, so a flood can delay a notification but not suppress it (#588).
After the PC clock steps back (an NTP correction), attempts are still sent (#589). Nothing is
monitored or pushed while you are logged out without linger (section 4 step 2), for example at
the greeter after a reboot: those attempts appear in the page history at your next login, never
as a notification (#587, accepted; the opt-in Android heartbeat of section 2h is the observer
outside the PC). The first attempt of a burst is sent 3 s later as one summary; then at most one notification every 30 s and 20 per
hour, the counts accumulating meanwhile (a failed delivery is retried twice, then its counts
are added to the next notification and re-sent on their own every 15 minutes until delivered,
GitHub #603, so a failed delivery loses no counts on the PC side). **Accepted residual (GitHub #604, spec W-11 of `AI/architect_spec_remote_web_push.md`):** each summary carries only the attempts since the previous *accepted* send, and an offline phone receives only the newest summary, because the push service replaces an undelivered message with the same `Topic` (RFC 8030 section 5.4) and the service worker shows every alert under the same notification tag. A "Delivered" reply only means the push service accepted the message, so the replaced counts are not re-added: after many attempts and one more after 30 s, the lock screen can show "1 wrong password" instead of the real total. The page history lists every attempt and stays the source of truth. Any process running as
you can forge lock-screen journal lines and therefore cause **false notifications** (bounded by
these limits), exactly like the false alerts of section 2c.

**Activity notices** (security review 2026-11-10, #478). The same devices are also told, with
their own topic (derived from the kind name `soosactivity`, section 2d), when **the stored passkeys change** (a passkey added or removed, by
the enrollment ceremony, by `soos-remote passkeys remove` or by a direct edit of
`remote-passkeys.json`; section 8, "Passkey changes are reported") and when **the PC is unlocked
over the Internet** (an accepted `POST /api/unlock` through Funnel; a tailnet unlock is not
notified). The text is fixed: "Activity on your PC — A passkey was added", "… PC unlocked over
the Internet" (counts when several events are merged), or "Update from your PC — Open soos for
details" with `push_previews = "generic"`. It carries counts only, never a fingerprint, a time or
an identity (the one exception is the proximity tap unlock part described below). The first notice goes out at once, then at most one per minute (events in between
are merged); one attempt per device, no retry, outside the 20-per-hour alert budget. A Funnel
login and a camera view send **no** notice (camera: owner decision of 2026-10-07; both are owner
questions of #478).

The **intruder alarm** (GitHub #743) adds its counts to the same activity notice, before the
other sentences: "Intruder alarm: the PC rang after wrong passwords on its lock screen" (`n` alarms:
"{n} intruder alarms on the PC after wrong passwords on its lock screen") and, when the alarm
fired but the PC could not ring, "Intruder alarm triggered, but the PC could not ring" ("{n}
intruder alarms triggered, but the PC could not ring"). The encrypted payload gains
`intruder_alarms` and `intruder_alarms_silent` only when one of them is not zero
(`PAYLOAD_VERSION` stays 1). With `push_previews = "generic"` the notice keeps "Update from your PC —
Open soos for details" and never names the alarm.

A **proximity tap unlock** (GitHub #684, `Docs/PROXIMITY_TAP_UNLOCK.md` section 2, off by default
on the PC) adds one sentence after the intruder alarm sentences: "PC unlocked by a tap on the
paired phone a1b2c3d4 at 2026-12-22 14:05 UTC" ("{n} tap unlocks from the paired phone a1b2c3d4,
the last at …" when several are merged). Unlike the other parts of the activity notice it carries
a time (the UTC minute of the newest tap unlock on the PC clock) and a fingerprint (the eight hex
digits of the paired phone's device id that the daemon logs); the encrypted payload gains
`tap_unlocks`, `tap_last_unix_ms` and `tap_phone` only when a tap unlock is reported, and the
notification still has no event time of its own. The daemon unlocks, so `soos-remote` learns of
it by asking: while Web Push is active it sends the daemon one bounded request
(`RequestKind::TapUnlockNotice`, own uid, root peer required, connect 250 ms, exchange 500 ms,
one connection per request, closed once the answer is read) every 5 s while the daemon serves it
and every 60 s otherwise; a request that fails after a served one is retried every 5 s, at most
12 times in a row. It reports each accepted tap unlock once. A tap unlock made while
`soos-remote` is stopped is not reported later. Every subscribed device gets the notice, the
paired phone included when it is subscribed. The tap part adds at most 182 bytes to the payload:
with a host name of at most 131 bytes the notice always fits the 1024-byte body; with the longest
one (253) it fits while every merged count is below 100. A notice that would not fit is sent
without the tap sentence, then without the tap part, so a tap unlock never costs the other parts
(`Docs/PROXIMITY_TAP_UNLOCK.md` lists the limits).

**Setup** (owner steps, nothing is enabled by `scripts/install_remote.sh`; `scripts/setup.sh` of section 4 does steps 1–3 for you):

1. Make section 2c work first (`password_alerts = true`) and set `rp_id` (section 2b).
2. In `remote.toml`:

   ```toml
   push_notifications = true
   # Optional: the VAPID contact (default https://<rp_id>, which names this PC to the push
   # service). Apple refuses localhost and reserved names with 403 BadJwtToken; a mailto:
   # address that does not identify you also works and keeps the host name out of the JWT.
   # vapid_subject = "mailto:you@example.com"
   # Optional: "generic" hides source and account on the lock screen.
   # push_previews = "detailed"
   ```

3. Make the push sender listen for your account. `scripts/setup.sh` does it for you; by hand,
   after `scripts/install.sh` (it installs `/usr/libexec/soos/soos-push-sender` and the system
   units `soos-push-sender@.socket` and `soos-push-sender@.service`; with another `--prefix` also
   the drop-in `soos-push-sender@.service.d/prefix.conf` that runs `<prefix>/libexec/soos/soos-push-sender`), as root:
   `systemctl enable --now soos-push-sender@$(id -u <you>).socket`, then, as you,
   `systemctl --user restart soos-remote`.
4. On the iPhone, open the app **from the home-screen icon** (section 4); on Android, open the
   page in Chrome, Samsung Internet or Firefox, installed or in a tab (section 2h). Tap
   **Turn on notifications** (tab Settings) and allow them. The page then lists the device ("Apple device,
   enabled …" with an endpoint on `web.push.apple.com`, "Android / Chrome (Google) device" on
   `fcm.googleapis.com`, "Firefox (Mozilla) device" on `updates.push.services.mozilla.com`).
5. Tap **Send a test**. Then lock the phone and type a wrong password at the PC's lock
   screen: one notification arrives within about 10 s.

**Devices.** At most 4 devices receive notifications. The page lists each one (push service and
date). Anyone signed in to the page (your tailnet identity, or a Funnel passkey session) can add
a device, so check the list after enabling and whenever a device is unknown:
`soos-remote push list` prints `<N>  <push host>  created <unix time>`,
`soos-remote push remove N` removes one, and `soos-remote passkeys remove N` ends the Funnel
sessions of a passkey that is not yours. When the browser renews a subscription, the service
worker names the endpoint it replaces (`replacesEndpoint`) and the PC swaps the two in one store
update, so a renewal never leaves a stale device in one of the 4 slots. Some browsers (Android
and iPhone alike) give the worker no old subscription, or the two endpoints together exceed the
2048-byte request limit: the stale device then stays until the push service reports it gone
(404/410) or `soos-remote push remove N`. `soos-remote push reset` replaces the push key and
removes every device (each phone must tap *Turn on notifications* again); use it as well if the
page says the notification store was removed.

**Topics and `soos-remote push reset`.** The `Topic` header of each message kind (alert summary,
back-online notice, activity notice, test) is an opaque per-install value derived from the VAPID
private key (HKDF-SHA-256 of the key with the kind name, ADR 2026-12-12 "Opaque Per-Install Web
Push Topics"); the kind names `soosalerts`, `soosonline`, `soosactivity` and `soostest` are only
the derivation inputs and are never sent. The value is the same at every service start, so the
push service still replaces an undelivered message by a newer one of the same kind. A
`soos-remote push reset` draws a new key and therefore new topics: messages still pending at the
push service for the removed devices are neither replaced nor withdrawn, they are delivered (or
expire after the 12-hour TTL) to those old subscriptions, which the PC no longer uses; the
re-enabled devices start with the new topics.

**How it works.** All keys and all cryptography stay in `soos-remote`: the VAPID key and the
subscriptions live in `remote-push.json` (`0600`, next to the passkey store, at most 4
subscriptions, never rewritten when invalid; only the service start and `push reset` create
it). For each notification `soos-remote` encrypts the payload with the phone's keys, signs a
VAPID token (ES256, 12 h) and hands the encrypted body over a `0600` Unix socket to
`soos-push-sender`. The sender is a separate **system service**, one instance per desktop user
(ADR 2026-10-23 "Push Sender as a Sandboxed System Service"): PID 1 listens on
`/run/soos-push/<uid>/push.sock` (`soos-push-sender@<uid>.socket`, owned by your uid, mode
`0600`, in root-owned `0755` directories) and the first connection starts
`soos-push-sender@<uid>.service` as a **dynamic uid** (`DynamicUser=yes`): never root, never your
uid, no capability, so it cannot read your files nor signal or trace your processes even outside
its mount sandbox. It serves only the peer whose `SO_PEERCRED` uid is the instance uid, and
`soos-remote` only talks to that socket when it is owned by your uid and its listener is PID 1
(uid 0). The sender is the only part of the companion with
network access (`AF_INET`/`AF_INET6`), it holds no key, accepts only `https://` endpoints on
`web.push.apple.com`, `fcm.googleapis.com` and `updates.push.services.mozilla.com`, refuses
the whole request if any resolved address is private (loopback, LAN, tailnet `100.64.0.0/10`
and `fd7a:115c:a1e0::/48`, …), follows no redirect, uses no proxy, and gives up after 10 s.
Its sandbox hides `/home`, `/root` and `/run` (except the two systemd-resolved `resolv.conf`
files, read only, so names resolve on Ubuntu) and the system logs (`/var/log`, the journal
included, and `/var/lib/systemd/coredump`), so it cannot read your files, `remote.sock`, the
session bus, `tailscaled` or the system journal. These are file-system limits: over TCP a
compromised sender could otherwise connect to this PC's own Tailscale address, where
`tailscale serve` hands the request to `remote.sock` with your tailnet identity (section 2,
known gap), and to loopback services; the address filter above applies to its own push requests
only. The system unit therefore also carries a kernel egress IP filter, `IPAddressDeny=` with
`IPAddressAllow=` exceptions (review finding
RPSHB-01, #605; ADR 2026-12-11 "Push Sender System Unit Egress IP Filter"):
`IPAddressDeny=localhost link-local multicast 0.0.0.0/8 ::/128 100.64.0.0/10 fd7a:115c:a1e0::/48`
with `IPAddressAllow=127.0.0.53/32 127.0.0.54/32 100.100.100.100/32 fd7a:115c:a1e0::53/128`.
systemd enforces it with a cgroup BPF program on every packet of the service, whatever code
sends it: loopback, link-local, multicast and the whole tailnet (`100.64.0.0/10`,
`fd7a:115c:a1e0::/48`, this PC's own Tailscale address included) are unreachable, except the
single-host DNS resolvers the sandbox uses (the systemd-resolved stubs `127.0.0.53` and
`127.0.0.54`, Tailscale MagicDNS `100.100.100.100` and `fd7a:115c:a1e0::53`). Private LAN
ranges (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7`) stay reachable on purpose,
so a PC whose DNS server is on the LAN keeps its notifications; the sender's own resolver still
refuses them as push destinations. A host whose resolver is another loopback or link-local
address (for example a local `dnsmasq` or `unbound` on `127.0.0.1`, or an IPv6 router at
`fe80::1`) cannot resolve names inside the sandbox and every notification fails (fail closed);
the workaround is a drop-in (`systemctl edit soos-push-sender@.service`, as root) with
`IPAddressAllow=<that address>/32` (or `/128`). The retired legacy user unit
`soos-push-sender.service` had no egress IP filter: a user service manager cannot attach the BPF
program and would ignore the directive without a word, so that unit was not protected against
this path; it is no longer shipped and `scripts/install_remote.sh` removes an earlier copy (#752). At start-up the sender checks that sandbox itself (a
read-only tmpfs over `/run`, `/home` and `/root` with nothing mounted back inside the last two,
and `/var/log` not listable) and refuses to start otherwise (exit 78).
Its logging filter is fixed in code (no `RUST_LOG`): the HTTP and TLS libraries never log the
endpoint or the request. A 404/410 answer removes the device; other refusals are shown as
"The push service refused the last notification".

**Why a system service (Ubuntu 23.10 and later).** Earlier versions ran the sender as the user
unit `soos-push-sender.service` (retired since, see below). The user
manager is unprivileged: each sandbox directive needs an unprivileged user namespace, which
Ubuntu denies by default (`kernel.apparmor_restrict_unprivileged_userns=1`), so that unit exits
with `status=226/NAMESPACE` ("Failed to set up mount namespacing: Operation not supported") and
setup failed in its companion phase. The system manager applies the same sandbox, and more
(`ProtectControlGroups=`, `ProtectProc=invisible`, `ProcSubset=pid`, `RemoveIPC=`), without any
user namespace, on Ubuntu, Debian, Fedora and Arch alike. `scripts/setup.sh` migrates an existing
install: it enables the system socket, then runs
`systemctl --user disable --now soos-push-sender` (a rollback re-enables it). When the companion
phase of setup fails and rolls back, the socket the root half enabled is kept: it is idle (the
sender only starts when `soos-remote` connects) and setup prints how to disable it,
`sudo systemctl disable --now soos-push-sender@<uid>.socket`. Removing a package (`rpm -e`,
`pacman -R`, `apt remove`) or running `scripts/uninstall.sh` disables every instance; a package
upgrade (`dpkg -i`, `dnf upgrade`, `pacman -U`) runs `systemctl try-restart` on every enabled
instance so a running sender moves to the new binary and sandbox (GitHub #606); after an update
with `scripts/setup.sh` or `scripts/install.sh` (live install) the installer does the same; after a
staged (`--destdir`) or `--skip-systemd` install, run `sudo systemctl try-restart 'soos-push-sender@*.service'`
yourself. `soos-remote`
uses the system socket `/run/soos-push/<uid>/push.sock` only; an explicit `push_socket_path` is
the only socket tried (its listener must then run as your uid).

**The user unit is retired (GitHub #752).** The earlier user unit `soos-push-sender.service` is
no longer shipped: a user service manager cannot attach the cgroup program of an egress IP filter
(`IPAddressDeny=`/`IPAddressAllow=`, review finding RPSHB-01, #605) and ignores those directives
silently, and the unit exits `226/NAMESPACE` on Ubuntu 23.10 and later. `soos-remote` no longer
falls back to its `$XDG_RUNTIME_DIR/soos-push/push.sock`, and `scripts/install_remote.sh` neither
builds nor installs it: an install or update over an earlier one runs
`systemctl --user disable --now soos-push-sender.service` and removes
`~/.config/systemd/user/soos-push-sender.service` (and its enablement link) and
`~/.local/bin/soos-push-sender`; `--uninstall` does the same. A host where nobody can enable the
system service as root has no push notifications; the rest of the companion works unchanged. A
user drop-in `~/.config/systemd/user/soos-push-sender.service.d/` written for the old unit is
left in place and is inert; delete it if you like.

**Limits.** A compromised sender keeps outbound network access to public and LAN addresses
(the egress filter above blocks loopback, link-local and the tailnet), can reach **abstract**
Unix sockets of the host (not files, so no sandbox directive hides them), and can forge
answers (at worst a wrong delivery state or a removed device). On a host whose
`/etc/resolv.conf` points into `/run` somewhere else than the two systemd-resolved files (for
example `/run/NetworkManager/resolv.conf`), the sender cannot resolve names inside its sandbox
and every notification fails; `scripts/setup.sh` prints a warning when it detects this. The
workaround is a drop-in (`systemctl edit soos-push-sender@.service`, as root) that adds
`BindReadOnlyPaths=-<that file>`. The sandbox and the delivery to the iPhone are verified on the
owner's hardware for the retired user unit (matrix rows RMC74 and RSH18); the system unit is verified
under a real systemd in Docker (row PSS14) and still needs the owner's check on Ubuntu 24.04.
Check the unit with `systemd-analyze security soos-push-sender@<uid>.service`.

The sender refuses to start (exit 78, not restarted; `journalctl -u soos-push-sender@<uid>`
shows "sandbox not detected", "instance identity refused" or "socket setup failed") when it is
run by hand, when a drop-in removes `ProtectHome=yes`, `TemporaryFileSystem=/run:ro` or
`InaccessiblePaths=`, when a drop-in mounts something back inside the hidden `/home` or `/root`
(for example `BindPaths=/home/you`), when it would run as root or as the instance uid (a drop-in
removing `DynamicUser=yes`), and when its standard input is not the listening socket. A mount
table containing a mount point that is not valid UTF-8 also makes it refuse to start (fail
closed). A bind added under `/run` by a drop-in (for example `BindReadOnlyPaths=/run/dbus`) is
**not** detected: the resolver binds legitimately add files there.


## 2e. Page design

The page has the look of the desktop app (GitHub #921, ADR "[2026-12-25] New Interface of the Phone Page"; it amends
the look of ADR "[2026-10-06] soos Brand Direction Applied to the `soos-remote` Web App"). Every screen, state and
sentence, the formulas of the drawings and the exact measures are in `AI/architect_spec_phone_interface.md`; the
approved picture is `Docs/prototypes/phone_app_prototype.html`; the movements are in `Docs/UI_MOTION.md` section 14.

- **Five tabs.** **PC** (state, battery, one main button at a time: *Unlock the PC*, *Lock now* or *Try again*), **Live** (camera), **Protect** (Find my PC, Locate this PC,
  Intruder alarm, Lost mode), **Activity** (failed passwords and offline periods) and **Settings** (notifications,
  passkeys, tour, guide, sign out). The sign-in and "Link this phone" screens have no bar. It is one page: no router and
  no address for a tab. A function that is off keeps its row and says "Off on this PC. It can be turned on in soos on
  the PC, in Settings."
- **The files.** `index.html` holds every screen; no element id is made by script. `app.js` holds the logic and writes
  text, classes and data attributes only. `scene.js` holds every drawing and every movement, in two marked parts (the
  curtain of the start-up, the drawings), and is the only file that writes a style. It reads the listed data attributes
  and what `app.js` hands to it, asks the network for nothing and writes no text. `style.css` holds the tokens, one dark
  block and one reduced-motion block.
- **One set of tokens with the desktop app.** `style.css` declares the palette as custom properties named after the
  constants of `crates/gui/src/theme.rs` (`--blue` = `BLUE`, `--danger-text` = `DANGER_TEXT`, ...), with the same
  values: brand blue `#0047BB`, Brilliant White `#EDF1FF`, ink `#101820`, pink `#E59BDC`. Components use role tokens
  only (`--card`, `--accent`, `--bad`, ...). The transparent values are listed in the
  two role blocks and nowhere else. The corners of 12.5, 17.5 and 26 px belong to the phone.
- **Light by default, dark through `prefers-color-scheme`.** No manual switch: it would need storage. `theme-color` is
  `#0047BB` in light and `#00317F` in dark, the top of the cascade.
- **Layout.** The cascade fills the window. The tiles scroll inside a frame with rounded corners, under the logo and
  above the bar. On a tablet, a computer or a phone lying down everything keeps one centred column of 480 px at most.
- **The bar follows the phone.** Its two bottom corners take the corner of the screen minus their distance to the edge.
  No web page can read that corner. The home-screen app of an iPhone has a table by screen size, written as media
  queries; any other home-screen app uses 40 px; a browser tab has no corner to follow. The Android app can give the
  exact number in the fragment of the address (`/#r=47`, 0 to 80), which never reaches the server and is kept nowhere.
- **The state is always written.** The monitor, the reach, the bands and the colours repeat what a text says, and are
  hidden from assistive tools.
- **Sheets.** Every protected action asks its question in a sheet (`<dialog>`), then asks for the passkey in the same
  one. Its button answers only once the sheet stands still, 0.5 s after it opened at the earliest, and only to a press
  that starts on it: a double tap or a held key never confirms. The focus starts on "Cancel". No request leaves before
  that button. "Cancel", Escape, the back gesture and a tap outside stop the passkey check itself
  (`AbortController`); an answer that comes later is thrown away without a request. The sheet closes, and sends nothing,
  when the session ends, when the PC changes state and when the page is left. A question also closes when the page is
  hidden or when the PC stops answering, so that no button waits for a press. A passkey check that already runs does not
  stop there: on a phone the window of the passkey itself can hide the page, and its answer is a new act of the person,
  with the fingerprint, the face or the code of the phone. The button of the action stays off until the PC answered.
- **Lines and messages.** Each function has its own line under its button, read aloud, where the answer of the PC stays
  until the next action. The short message at the bottom (2.4 s) is for a success or a cancelled check only, never for a
  refusal.
- **When the PC does not answer** nothing old is shown as current. After 45 s without news, or after a failed return to
  the page, the state is "Unreachable", the buttons are off with the reason, and the page tries again by itself with
  longer and longer pauses (2 s, then twice as long each time, 30 s at most), only while it is visible; the pauses start
  again once the state was read. An answer that the stream overtook is not drawn. When the PC answers again, the ring,
  the alarm and the camera are asked at once, the rest with the next try, and "All quiet" waits for the new list.
  Whatever could not be read (attempts, times offline, notifications, passkeys, camera, ring, alarm) is asked again with
  the next news of the PC, 15 s at most; a ring or an alarm that could not be read three times in a row says "It cannot be
  read now". While Live is on screen, a camera view that is open on another device is followed each second, and for 3 s
  after "Stop" the page never takes the view that it just ended for one of another device. "Signed out" is said only when
  the PC ended the session.
- **A signed-in phone knows what is open to it.** `GET /api/auth/state` tells a caller with a web session whether
  locking and the position are allowed from its network, and whether the camera is allowed while the PC is unlocked. The
  page says so instead of offering a button that would be refused. A caller without a session gets the answer of before.
- **Intruder alarm row** (GitHub #743 part 1c, section 2n). It adds no element id: `app.js` finds every node with
  `intruderSection.querySelector(".intruder-…")` and writes text with `textContent` only. Every sentence is a fixed
  English string (`INTRUDER_REASONS`, `INTRUDER_RESULTS`); only `threshold` (1 to 10), `count` (0 to 10) and
  `remaining_s` (0 to 30) are inserted, each after an integer and range check. "Armed" is written only while the PC says
  that it watches; otherwise "Armed, but it cannot ring now" and why. The number of wrong passwords is saved by its own
  button: a number that was not saved is never used. "Stop the sound" (`ring-stop`, no passkey) leaves the alarm armed.
  Arming needs no passkey; disarming and the number do. While it rings or flashes, the tab Protect carries a mark. The
  status is polled every second only while the alarm fires, rings or flashes; a refused disarm is never retried.
- **Notifications.** No on/off switch: "on" is about this phone, and is written only when its permission, its
  subscription and the answer of the PC agree. The devices are listed by push service, because the PC does not know the
  model of a phone.
- **Accessibility.** Text contrast of at least 4.5:1 in both themes, computed by a test against every band that can be
  behind the glass; a 3 px focus ring; buttons of 52 px and targets of 44 px at least; the size of text of the system is
  followed; zoom kept; reduced motion respected. Only the state, the line of each function and the message are live
  regions, so a change of tab reads nothing by itself. A button that is off is the same button at 42 % opacity, with the
  reason under it.
- **Motion** (ADR "[2026-10-13] Motion System for soos-gui and soos-remote", `Docs/UI_MOTION.md`; the page is its section
  14). Motion explains a change and never leads it. The tokens (`--t-fast` 120 ms, `--ease-standard`, ...) mirror
  `crates/gui/src/theme.rs`; five more belong to the phone. `scene.js` moves the start-up, the change of tab, a row and
  a sheet; `style.css` the presses and the colours; `app.js` only calls `document.startViewTransition`, for the full
  screen of the camera on phones without element fullscreen, when the browser has it. Under `prefers-reduced-motion`
  every movement is removed and the page changes at once.
- **Weight.** A first load is at most 260,000 bytes without the font, pinned by PHI4 (225 kB before the new
  interface). The font adds 19.7 kB once: the browser keeps it.
- **Start-up** (matrix BRV8–BRV11). Every load plays the curtain of `Docs/UI_MOTION.md` 14.2: the bands of the locked
  PC light up and fall into the cascade, in about 3.5 s. A touch, a key or the wheel ends it, and that gesture reaches
  nothing under it. The real state is written under it from the first moment. Nothing is created with reduced motion, on
  a hidden page or in a browser that lacks a part; a hidden page, `pagehide`, a switch to reduced motion, an exception
  or the 12 s cap end it; the end removes every listener, timer and element that it added. `scene.js` is the twelfth
  embedded asset (`AssetId::SceneJs`, `GET /scene.js`, public like the others, `Cache-Control: no-store`, unchanged
  CSP), a classic script at the top of `<body>`, so that the page is covered before it is built. The Playwright bench
  runs with reduced motion, except `motion.spec.mjs` and `reveal.spec.mjs`, and `scripts/capture_readme_web.sh` passes
  `--force-prefers-reduced-motion`: no README picture contains the start-up.
- **Letters.** Geist, weights 400 to 600, one file of 20 kB that the PC serves (`AssetId::Font`,
  `GET /geist-6db7e691.woff2`, public like the others). `app.js` adds the class that asks for it, so a page whose
  script does not run, and the time before the file is there, use the font of the phone; a letter that Geist does not
  have does so too. All digits have the same width. The name of the file is the start of its SHA-256, and this answer
  alone is kept by the browser (`Cache-Control: private, max-age=31536000, immutable`, only with status `200`).
  `scripts/build_fonts.py` makes the file from the official release; licence OFL 1.1 in `LICENSES/Geist-OFL.txt`.
- **Icons.** `icon.svg` (also the favicon) is the owner's star mark: the blue square with the two
  pale star spikes on top, no shape edge to edge with another (ADR 2026-12-26 "The SOOS Logo Is One
  Welded Shape"; the PNG files below did not change with that drawing). `apple-touch-icon.png`
  (180 x 180, opaque RGB, deterministic bytes) is generated from it on a developer machine:

  ```bash
  rsvg-convert -w 180 -h 180 crates/remote/assets/icon.svg \
    | magick png:- -background '#EDF1FF' -alpha remove -alpha off -strip \
        -define png:color-type=2 -define png:exclude-chunks=date,time,tIME \
        png:crates/remote/assets/apple-touch-icon.png
  ```

  The manifest uses `theme_color` `#0047BB` and `background_color` `#EDF1FF`; the
  `theme-color` meta is `#0047BB` and the iOS status bar is `black-translucent` over the band.
- **Android icons** (ADR 2026-10-09 "Android Support for the `soos-remote` Phone Companion and
  Web Push", section 2h). The manifest also carries `id` `/` (equal to `start_url`, so a later
  `start_url` change never installs a second app) and three PNG icons: `icon-192.png` and
  `icon-512.png` (`purpose` `any`, full-bleed renders like the touch icon) and
  `icon-maskable-512.png` (`purpose` `maskable`). The maskable icon draws the 508-unit mark at
  408 px centred on the brand blue `#0047BB`: the blue parts of the tile merge with the
  background, so the visible mark is the two pale spikes, whose tips lie 204 px from the centre,
  inside the maskable safe zone (a circle of radius 40 %, 204.8 px of 512), and circular or
  squircle launcher masks never cut it. The notification badge `badge-96.png` is an alpha-only
  white silhouette of the pale spikes (blue becomes transparent): Android draws a badge from its
  alpha channel only. The four files are generated deterministically from `icon.svg` on a
  developer machine (rsvg-convert 2.63.2, ImageMagick 7.1.2; two runs give byte-identical files
  that carry only `IHDR`, `IDAT` and `IEND`):

  ```bash
  A=crates/remote/assets
  # Full-bleed "any" icons (opaque RGB), like apple-touch-icon.png.
  for n in 192 512; do
    rsvg-convert -w "$n" -h "$n" "$A/icon.svg" \
      | magick png:- -background '#EDF1FF' -alpha remove -alpha off -strip \
          -define png:color-type=2 -define png:exclude-chunks=date,time,tIME \
          "png:$A/icon-$n.png"
  done
  # Maskable: the 508-unit mark at 408 px, centred on the brand blue (spike tips 204 px from the
  # centre, inside the 204.8 px safe-zone circle of a 512 px icon).
  rsvg-convert -w 408 -h 408 "$A/icon.svg" \
    | magick -size 512x512 'xc:#0047BB' png:- -gravity center -composite -alpha off -strip \
        -define png:color-type=2 -define png:exclude-chunks=date,time,tIME \
        "png:$A/icon-maskable-512.png"
  # Badge: alpha-only white silhouette of the pale star spikes (blue -> transparent, pale -> opaque).
  rsvg-convert -w 96 -h 96 "$A/icon.svg" \
    | magick png:- -alpha off -colorspace Gray -level 30%,90% -background white -alpha shape -strip \
        -define png:color-type=6 -define png:exclude-chunks=date,time,tIME \
        "png:$A/badge-96.png"
  ```

  The generated files are `crates/remote/assets/icon-192.png`, `icon-512.png`,
  `icon-maskable-512.png` and `badge-96.png`; the 180 px `apple-touch-icon.png` stays for iOS.
- **Unchanged by the brand redesign.** The Content Security Policy, `app.js`, `sw.js`, every
  element id and label, and the routes (the later Android support of section 2h kept the CSP and
  every element id, but changed the login label, `app.js`, `sw.js` and added the four PNG
  routes). The page loads nothing from a CDN (its one font file came later, see Letters) and contains no raster
  from the brand archive. The later camera card (section 2f) is built by `app.js` at runtime with
  the same tokens and adds no element id.

## 2f. Live camera view (off by default, on after `scripts/setup.sh`)

The page can show the PC's camera live (ADR "[2026-10-07] Live Camera View in `soos-remote`
Through the Daemon Preview Channel", GitHub #345): to check who is in front of the PC, or that
nobody is. `soos-remote` never opens the camera itself. `soos-daemon` stays its only owner and
`soos-remote` asks it for its latest frame over `/run/soos/daemon.sock`
(`RequestKind::PreviewFrame`, the same channel the soos desktop app uses), so face unlock, presence
auto-unlock and the view share one capture.

**Double opt-in.** Both sides are off in their code defaults, but the one-command
`scripts/setup.sh` turns both on unless you pass `--camera-view off`: it writes `camera_view` (and
`camera_view_funnel`) to `remote.toml` and, when `/etc/soos/daemon.toml` does not exist yet,
creates it with the `[preview]` section below and restarts the daemon (an existing `daemon.toml`
is never edited). No frame reaches the phone unless **all** of these hold; every unknown or failed
check refuses:

- in `/etc/soos/daemon.toml` (root, `Docs/DAEMON.md` §1.5): `[preview] enabled = true`, your
  UID in `allowed_uids`, and `remote_view = true` (default `false`, the daemon-side opt-in for
  the companion);
- your UID owns an active **local seat session** at the PC (`CLASS=user`, a seat, `REMOTE=0`,
  active; a locked session counts). There is no view after a full logout, from an SSH-only
  login or under a lingering user manager (the same rule now applies to the soos desktop app
  preview);
- the requesting process itself runs inside such a local seat session, or under your own user
  manager (`soos-remote.service`) while your UID owns **no remote session** (ADR 2026-10-12, the
  rule the root face unlock path already applies): while an SSH session of yours is open, or a
  process left running from one (for example `tmux`), the view is refused (`camera_refused`);
- in `remote.toml` (section 5): `camera_view = true` (requires `rp_id`); over Funnel also
  `camera_view_funnel = true` (requires `camera_view` and `allow_funnel`), otherwise the view
  is tailnet only and a Funnel caller gets `403 camera_tailnet_only`;
- the owner's session is **locked** (`LockedHint`, the session the lock route picks), unless
  `camera_view_unlocked = true` (default `false`; security review 2026-11-10, GitHub #595):
  while it is unlocked `POST /api/camera/start` answers `409 session_unlocked` (`409
  no_session` without a session) before the passkey assertion is read, and a running view
  ends at the next 5 s check after the session unlocks. A passkey holder therefore cannot
  watch the owner working at the unlocked PC. This rule is enforced by `soos-remote` only (the
  daemon still accepts any active local seat session); the status is as truthful as
  `LockedHint` (section 3);
- the kill switch `/etc/soos/disabled` is absent (section 2a): while it exists the camera
  options, start and stream answer `403 camera_disabled`, and a running view ends at the next
  5 s check.

| `remote.toml` key | Default | Bounds |
|---|---|---|
| `camera_view` | `false` | TOML boolean; requires `rp_id` |
| `camera_view_funnel` | `false` | TOML boolean; requires `camera_view = true` and `allow_funnel = true` |
| `camera_view_unlocked` | `false` | TOML boolean; `true` also allows a view while the owner's session is unlocked |
| `camera_max_view_s` | `120` | 10..=300 seconds per view |
| `camera_fps` | `5` | 1..=10 frames per second |
| `camera_width` | `640` | `640` (source size, at most 640x480) or `320` (2x downscale) |
| `camera_quality` | `70` | 50..=85 (JPEG quality) |

A value out of range (`0` included, never "unlimited") is refused at start-up (exit 78), never
clamped; the range keys are checked even while `camera_view = false`. `camera_view` does not
require `push_notifications`.

**Fresh passkey check per view.** Every view, on the tailnet as over Funnel, starts with a fresh
passkey assertion with user verification (Face ID, fingerprint or screen lock) over a new single-use challenge
of purpose `CameraView` (`POST /api/auth/camera/options`), distinct from the unlock challenge;
a web session, a cookie or an earlier assertion never starts a view. Failures count against the
same 5-failures lockout as unlock. A successful `POST /api/camera/start` reserves the view and
returns a single-use stream token (256 random bits, valid 10 s, bound to the caller's class and
Funnel session, carried only in the path, never logged); the page then opens
`GET /api/camera/stream/<token>` with `X-Soos-Action: camera-stream`.

**One view, bounded.** One view at a time for the whole PC (`409 view_in_progress`) and a
maximum duration of `camera_max_view_s`. There is **no cooldown** between views (removed at
the owner's request on 2026-10-07): right after a view ends (stop, maximum duration, error) a
new one can start at once, still behind its own fresh Face ID assertion and the shared
failure lockout. The view also ends on *Stop the view*
(`POST /api/camera/stop`, any signed-in caller may stop), when the tab Live is left, when the page is hidden or closed,
when the connection closes, when a part cannot be written within 2 s, when the Funnel web
session expires or, with `camera_view_unlocked = false`, the owner's session unlocks (both
checked every 5 s), when no new frame could be sent for 5 s, on a daemon
refusal, on an unsupported frame format and when the service stops.

**Transport.** The stream is served as `application/octet-stream` and carries
`soosframe`-delimited multipart parts: one baseline JPEG part per frame, each with its `Content-Length` (at most 512 KiB), at most `camera_fps` parts
per second, over the existing `tailscale serve` / `tailscale funnel` path. The page reads it
with `fetch` and a `ReadableStream` (bounded to 1 MiB of buffered bytes) and draws each frame
into a canvas; the Content Security Policy is unchanged (no `blob:` or object URL, no `<img>`
stream). It is deliberately not labelled `multipart/x-mixed-replace`: the iOS network stack
handles that type itself, splits the response and makes the page's `fetch` fail ("Load
failed", seen on the owner's iPhone on 2026-10-07). The `200` head is sent only once the first JPEG is ready (within 5 s); before that a
failure is a JSON error the page can explain (`camera_refused`, `camera_unavailable`,
`camera_format_unsupported`). The daemon converts MJPEG, NV12 and frames larger than 640x480
for the companion (ADR 2026-10-12: Grey, YUYV or RGB24 within 640x480, decimated by an integer
step, so a 640x512 sensor is shown at 320x256); `soos-remote` itself still contains no image
decoder.

**Full screen, landscape and portrait.** A tap on the picture, or its button, toggles **full screen**: the
picture fills the screen on a dark background, inside the safe areas, scaled to fit without cropping. Where the
browser offers element fullscreen (iPad, desktop browsers) the page also requests it; iPhone Safari has none, so there
the page uses a fixed full-viewport layer, which in the home-screen app covers the whole screen. Full screen is left by
a tap on the picture, by its cross ("Exit full screen"), by Escape, by the back gesture or the browser's own exit
gesture, and always when the view ends (stop, maximum duration, error, page hidden or left). "Stop" stays at hand.
One button switches between two modes, in the tile as in full screen, and names the mode it switches to:
**Portrait**, the picture as the camera takes it (the default), and **Landscape**, the picture turned by 90° so that it
fills a phone held sideways. Before GitHub #921 the two words had the opposite meaning. The mode is applied with a CSS
class only (the Content Security Policy is unchanged), is kept in memory for the life of the page, so the next view
starts in the same mode, and is never stored.

**Awareness.** The camera **LED** lights while the daemon captures, and stays on for about 10 s
after the last frame. The LED does **not** tell a person at
the PC that a remote view runs: while a session is locked and the screen is on, presence
auto-unlock scans every few seconds and keeps the camera, and so the LED, on anyway
(`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5), and some sensors have no LED that follows infrared
capture (security review 2026-11-10, GitHub #591, accepted residual). With the default
`camera_view_unlocked = false` a view runs only while the owner's session is locked. The
reliable sign is on the screen (GitHub #763, always on): while a view is served the daemon raises
a device-wide remote view flag that the lock-screen adapters show, the swaylock-plugin widget as
an amber "Remote camera view" line and the hyprlock label as `◉  Remote camera view`
(`Docs/LOCKSCREEN_WIDGET.md` §2.1); it appears within one lock-screen poll interval of the view
start and clears at most 5 s after the last frame. While the session is unlocked, the soos desktop app shows an amber "Remote camera view" notice
at the top of its window while it runs, and a status bar can poll `soos-lockstatus --once` (same
section). Not covered yet: the GNOME Shell lock-screen extension (follow-up of #763); no desktop
notification is sent. A view sends
**no push notification**, even with push configured (section 2d): the notification sent at
view start was removed at the owner's request (2026-10-07); push stays for the failed-password
alerts only. The journal records `camera view started`, `camera view ended` and `camera view refused` (fixed
text, at most one `refused` line per 5 s); `started` and `ended` name the path class
(`tailnet` or `funnel`) and the 8-hex fingerprint of the passkey that authorized the view (the
one `soos-remote passkeys list` prints), so the owner can tell later which passkey and which
path watched (GitHub #591), and the daemon logs one `info` line per companion
connection on its first frame, without any pixel data.

**No recording.** There is **no recording**, no snapshot and no still image: frames and JPEG
buffers live only in memory, the buffers `soos-remote` owns (daemon reply, converted pixels,
JPEG output) are zeroized on drop, nothing is written to disk, logged or sent through Web Push.
The encoder's internal working buffers are not zeroized (accepted residual). None of this
memory reaches swap or a core file (GitHub #593): the user unit sets `MemorySwapMax=0` and
`LimitCORE=0`, and `soos-remote` itself lowers `RLIMIT_CORE` to 0 and clears the dumpable flag
at start-up (`soos_remote::process_guard::disable_core_dumps`). Residuals: `MemorySwapMax=0`
needs the memory controller delegated to the user manager (the cgroup v2 default; without it
systemd ignores the setting and the pages may be swapped), and a hibernation image contains
all of memory, so use encrypted swap or disable hibernation. The phone itself can still
screen-record what it shows.

**Interaction with face unlock.** A view holds one daemon connection of your UID for its whole
duration and uses at most `camera_fps` of the per-UID preview quota (`[preview]
max_requests_per_sec`, 40 by default, shared with the soos desktop app). The daemon admits at most
`max_connections_per_uid` (`[peer_limits]`, default 2) connections per unprivileged UID, plus one
**auth-reserved** connection (ADR 2026-10-12): with a view open **and** the soos desktop app open, a face
request of a lock screen running as your user still gets that reserved connection, which serves
only one `Auth` request whose whole first request arrives within 200 ms (anything else is closed
unanswered). PAM writes its whole request before it shows "Looking for face" through the lock
screen's conversation (GitHub #558), so a slow conversation no longer misses the reserve. Root PAM callers (`sudo`,
the display manager) are not limited this way. The daemon closes an idle connection after
`connection_timeout_ms` (`[dispatcher]`, default 2500 ms) and every connection after its
lifetime and request caps; the client sends a request at least once per second, reconnects on
its own before those caps (after 25 s or 1000 requests, closing the old connection first and
waiting at most 200 ms for it) and abandons a daemon exchange that takes longer than 3 s, so
keep `connection_timeout_ms` at its default or above `1000 / camera_fps` ms.

**Not a security boundary.** The daemon recognises the companion by the peer process's cgroup
(the `soos-remote.service` user unit) and refuses it unless `remote_view = true`. This is an
administrative opt-in and an audit aid, **not a security boundary** against code already
running as you: such code can read the GUI preview with `allowed_uids` alone, start a unit
named `soos-remote.service`, or run `soos-remote` outside its unit (classified as a local
client, which bypasses `remote_view`).

**Third-party notice.** The JPEG encoder is the pure-Rust crate `jpeg-encoder`, used through
`soos-preview-jpeg` (`crates/preview-jpeg`, GitHub #671) (licence
`(MIT OR Apache-2.0) AND IJG`, allowed through a crate-scoped `deny.toml` exception); its IJG
terms require the following attribution, reproduced here because it comes through
`jpeg-encoder`:

> This software is based in part on the work of the Independent JPEG Group.

**Manual setup** (without `scripts/setup.sh`; `scripts/install_remote.sh` never writes
`daemon.toml`):

1. Make passkeys work first (`rp_id`, section 2b).
2. As root, add to `/etc/soos/daemon.toml` (replace `1000` with your UID, `id -u`) and restart
   the daemon:

   ```toml
   [preview]
   enabled = true
   allowed_uids = [1000]
   remote_view = true
   ```

   ```sh
   sudo systemctl restart soos-daemon
   ```

3. In `remote.toml`, set `camera_view = true` (and, for Funnel, `camera_view_funnel = true`),
   then `systemctl --user restart soos-remote`. `scripts/install_remote.sh` writes these keys
   commented out and prints the `daemon.toml` snippet; it never writes it.
4. On the iPhone, open the app from the home-screen icon and its tab **Live**. Tap **Start the view**, then
   **Start with my passkey**, and pass Face ID.

**Owner hardware check (matrix row RLC16).** With the setup above, from the iPhone home-screen
app on the tailnet:

1. a view starts after Face ID and shows live video within about 1 s, at about 5 fps, for up to
   120 s; the camera LED is on;
2. with the soos desktop app closed, face unlock at the PC's lock screen still works during the view;
3. no push notification arrives for the view, even when section 2d is set up;
4. *Stop the view* ends the view at once; a new start right after it succeeds (after Face
   ID, no countdown, no waiting);
5. a tap on the image shows it full screen; tapping again or the cross returns to the tile;
   **Portrait** / **Landscape** switches between the two modes, in the tile and in full screen;
6. after a full logout at the PC, a start is refused (`camera_refused`);
7. optionally, over Funnel with `camera_view_funnel = true`, steps 1 and 4 again (the frame
   rate over Funnel is bounded by Tailscale's relay throughput).

**Integration tests of the view.** The camera suites of `crates/remote/tests/it` run on a
frozen virtual clock, but the JPEG encoder runs on the blocking pool in real time. A test that
needs a part write blocked on a full socket buffer waits for it with
`common::camera::wait_write_blocked`: every quiet step lasts a full real `ENCODE_WAIT`, so a
slow debug encode on a loaded machine is never read as a blocked write. Only then does the test
move the virtual clock past `RESPONSE_WRITE_TIMEOUT_MS`. A shorter real wait made the write-stall
case of `camera_server_tests::test_rlc_view_end_conditions` flaky: the clock moved before the
write began, so the view was still `streaming` at the check.

## 2g. Battery level

ADR 2026-10-07 "Live Battery Level in `soos-remote`" (GitHub #346). On by default;
`battery_status = false` in `remote.toml` turns it off completely: no sysfs access at all, the
view is `{"state":"disabled",…}` and no `event: battery` is ever sent.

- **Source.** `soos-remote` reads the kernel power-supply class directory
  `/sys/class/power_supply` itself (the user service already runs as the owner and these
  attributes are world-readable). No daemon, D-Bus, UPower or dependency change. Only ten
  attributes are ever opened: `type`, `scope`, `present`, `capacity`, `status`, `energy_now`,
  `energy_full`, `charge_now`, `charge_full`, `online`. Supply names, serial numbers, model and
  manufacturer are never read or sent; nothing is ever written.
- **Bounds.** At most 64 class entries and 8 system batteries (one more → `unavailable`), entry
  names of at most 64 bytes of `[A-Za-z0-9_.:-]`, regular files only (opened with
  `O_NOFOLLOW | O_NONBLOCK`, then `fstat`), at most 32 bytes per value. One whole read runs on the
  blocking pool under 500 ms (the wait for a concurrent read included); at most one read is in
  flight, and every concurrent caller (the sampler, `GET /api/battery`, the first frame of a
  stream) shares that one read (single-flight). A read stuck in a hung driver makes every later
  attempt `unavailable` at once until it returns; no second thread is started.
- **Cadence.** While at least one event stream is open, a sampler reads every 5 s; with no
  stream open there is no sysfs traffic at all. `GET /api/battery` reuses a reading at most 5 s
  old.
- **Page.** The battery at the right of the state (tab PC) is fed only by `event: battery` on the existing
  `GET /api/events` stream (the page never fetches `/api/battery`): one frame right after the
  first `status` (and `alerts`) frame of every stream, then a frame only when the view changes.
  It is hidden while the PC is unreachable, while the stream is down (it reappears with the
  first battery frame of the reopened stream), while signed out and on a PC without a battery. It
  shows the level and one word: "On battery", "Charging", "Full", "Plugged in, not charging",
  "Plugged in" (charge state unknown, mains online), "Low, on battery" (20 % or less, not plugged
  in), and "Battery unknown" without a number when the PC cannot read it.
- **Aggregation.** One battery: its firmware `capacity` (never recomputed from energy). Several:
  energy-weighted when every battery reports a usable pair of the same kind (`energy_*` or
  `charge_*`), else the floor mean of the capacities, else unknown. Charge state: any charging →
  charging; else any discharging → discharging; else all full → full; else any not charging →
  not charging; else unknown. `external_power` is `true` when any non-battery system supply
  reports `online` 1 or 2, `false` when all report 0, unknown otherwise. `scope=Device`
  batteries (mice, headsets) and empty bays (`present=0`) are ignored.
- **`unavailable` and `no_battery`.** `no_battery` means a complete, readable scan found no
  system battery (a desktop). `unavailable` means the class directory could not be read
  completely (missing or unreadable directory, an invalid entry name or an unreadable `type`
  without any battery, a bound exceeded, a timeout, a stuck or failed read). A malformed value
  never becomes a guessed one: it is an unknown field.
- **Visibility.** Exactly that of `/api/status`: tailnet callers in `allowed_logins`, or Funnel
  callers with a web session; an anonymous Funnel request gets `403 login_required`, and a
  stream re-validates a Funnel session before every battery event.

```json
{"state":"present","percent":82,"charge":"discharging","external_power":false}
```

`state` is one of `present`, `no_battery`, `unavailable`, `disabled`; `percent` (0..=100),
`charge` (`charging`, `discharging`, `full`, `not_charging`, `unknown`) and `external_power` are
`null` unless `present` (and known). Matrix rows RBS1–RBS12; invariant `remote_battery_contract`.

## 2h. Android phones (Chrome, Samsung Internet, Firefox)

Android has full parity with the iPhone (ADR 2026-10-09 "Android Support for the `soos-remote`
Phone Companion and Web Push"): status, lock, unlock, alerts, push notifications, live camera
and battery level work the same way. Owner steps and caveats:

1. **Tailnet access.** Install the Tailscale app (Google Play or F-Droid), sign in to the same
   tailnet with a login listed in `allowed_logins`, and keep the VPN on for tailnet use. Funnel
   access (section 2b) needs no Tailscale app.
2. **Install the web app.** Open `https://<pc>.<tailnet>.ts.net` in Chrome, then menu →
   **Install app** (or **Add to Home screen**); in Samsung Internet, menu → **Add page to** →
   **Home screen**. The launcher uses the maskable icon (section 2e). If Chrome only offers a
   shortcut, it still opens the page standalone. Push works in a normal Chrome tab too: unlike
   iPhone, no installation is needed for notifications.
3. **Notification permission.** Tap **Turn on notifications** (tab Settings); on Android 13 or later the system
   also asks whether Chrome may post notifications (if refused: Settings → Apps → Chrome →
   Notifications). The site permission is under Chrome → Site settings → Notifications.
4. **Lock-screen privacy.** Notifications are shown on the **locked** phone with their full text by
   default (`push_previews` defaults to `"detailed"`: source, account and count). To hide it:
   Settings → Notifications → **Notifications on lock screen** → *Hide sensitive notifications*
   (or *Show conversations, default and silent* without content; names vary by vendor: Samsung
   "Lock screen → Notifications → Hide content"), and per app: Settings → Apps → Chrome →
   Notifications → the site's channel → *Lock screen* → *Hide sensitive content*. Or set
   `push_previews = "generic"` in `remote.toml`: the text is then only "Security alert on your
   PC — Open soos for details" on every phone.
5. **Passkey.** The passkey is stored by **Google Password Manager** (or Samsung Pass) and
   unlocked with **fingerprint or screen lock**; a screen lock is required. It is synced to the
   Google account (backup flags set), the same accepted risk as iCloud Keychain (section 8).
   Enroll it over the tailnet with `soos-remote enroll-code` as in section 2b. **Unlock** and
   **camera start** go straight to the fingerprint/face/screen-lock prompt: the page names the
   registered passkeys for these two signed-in ceremonies (ADR 2026-10-12 "Named Credentials on
   Authenticated Passkey Ceremonies of `soos-remote`"). **Sign-in** over Funnel still uses the
   discoverable flow (no credential is named to an anonymous client), so Android may show a
   passkey or provider picker there. Both phone-stored and password-manager passkeys are accepted.
   - **Preferred passkey service.** If a provider picker still appears at unlock, the passkey
     sits in another provider. Android 14 or later: Settings → **Passwords, passkeys & accounts**
     (Samsung: Settings → General management → **Passwords, passkeys and autofill**) →
     **Preferred service** → **Google Password Manager** (or Samsung Pass); under *Additional
     services*, turn off the other providers if the picker keeps appearing. Android 13 and older
     store passkeys in Google Password Manager only.
   - **Move a soos passkey out of Proton Pass** (or another third-party manager) to the phone:
     (1) first, in Proton Pass, open the item of `<pc>.<tailnet>.ts.net` and delete its passkey;
     (2) on the PC, `soos-remote passkeys list`, then `soos-remote passkeys remove N` for the old
     passkey (or keep it until the new one works, then remove it); (3) set the preferred passkey
     service as above; (4) with the phone on the tailnet (Tailscale VPN on), run
     `soos-remote enroll-code` on the PC and enroll **on the phone itself**: registration asks
     for the phone's own (platform) authenticator, so a desktop browser or a cross-device QR code
     flow may be refused; (5) check that unlock shows the fingerprint prompt directly. If the
     phone says the passkey **already exists**, the old soos passkey is still present in an
     enabled provider (for example Proton Pass): delete it there (step 1), or turn that provider
     off, then enroll again.
   - **Proton Pass** is supported as a passkey provider only (Android 14 or later); there is no
     "Sign in with Proton" (Proton offers no third-party sign-in provider, and the service opens
     no network socket). Its passkeys are synced (`BE = 1`), so with `device_bound_actions` set
     they sign in but cannot unlock or start the camera view (section 2r).
6. **Battery optimisation.** Pushes use `Urgency: high` and reach a phone in Doze, but vendor
   battery savers can still delay or drop them: set Chrome (and Firefox if used) to
   **Unrestricted** battery usage (Samsung: "Never sleeping apps").
7. **Push services.** Chrome and Samsung Internet use `fcm.googleapis.com` (device list label
   "Android / Chrome (Google)"); Firefox uses `updates.push.services.mozilla.com` ("Firefox
   (Mozilla)"). Both are in the existing allowlist; Google or Mozilla see delivery metadata,
   never the content (section 2d). Notifications carry the soos icon and a white star badge in
   the status bar, and a second burst under the same tag alerts again (`renotify`). The worker
   makes no request on push: the browser itself loads the two same-origin images when it shows
   the notification, and still shows it without them when the PC is unreachable.
8. **Firefox caveats.** The home-screen install opens like a browser shortcut on some versions;
   passkey support depends on the Firefox and Android versions (if no passkey prompt appears, use
   Chrome); Firefox must not be battery restricted for its push connection. Firefox fires
   `pushsubscriptionchange`; the page re-sends the subscription on every open anyway.
9. **Subscription renewal.** When the browser renews a push subscription
   (`pushsubscriptionchange`), the service worker re-sends it once to the PC with the page's
   exact request shape (`POST /api/push/subscribe`, `X-Soos-Action: push-subscribe`, aborted
   after 10 s, never retried). The server checks are unchanged, so it fails silently when the PC
   refuses it (off-tailnet, an expired Funnel session, four devices already registered); opening
   the app re-sends it. The request names the replaced endpoint when the browser provides it, so
   the stale device is removed in the same update (section 2d). Over Funnel, this single request refreshes the idle timer of a still-valid
   web session (its 8 h absolute lifetime is unchanged).
10. **Shortcuts/Tasker.** Not integrated; pointer only: the `POST /api/lock` call of section 4 can
   be issued by any HTTP automation app (Tasker, HTTP Shortcuts) over the tailnet with the same
   `X-Soos-Action: lock` header. Unlock still needs the page.
11. **Owner hardware check (matrix row RAN12).** On an Android phone (Chrome; Samsung Internet or
    Firefox if available): (1) over the tailnet with the Tailscale app, Chrome **Install app**
    adds the soos icon (maskable, not clipped) and opens standalone with the blue status bar;
    (2) enroll a passkey with `soos-remote enroll-code`, sign in over Funnel with fingerprint or
    screen lock; (3) **Turn on notifications** (Android 13+ system prompt accepted), the device
    list shows "Android / Chrome (Google) device"; (4) **Send a test** arrives with
    the soos icon and the white star badge; two failed-password bursts under the same tag both
    sound or vibrate; (5) a failed password at the PC with the phone screen off and Chrome set to
    Unrestricted arrives within about 1 min; (5b) with the Tailscale VPN and Funnel off, a
    failed-password notification still appears (the icon may fall back to the browser default);
    (6) lock and unlock from the phone work; (7) the iPhone home-screen app still works as
    before; (8) **RDB10**: after re-enrolling a passkey stored on the phone (item 5), **unlock**
    and **camera start** show the fingerprint/face prompt directly with no provider picker, over
    the tailnet and over Funnel; sign-in may still show the picker.

## 2i. Browser support

Policy (ADR 2026-10-13 "Browser Support Policy for the `soos-remote` Web App", GitHub #366,
owner decisions of 2026-10-13 on #355):

- **Mandatory browsers**: Safari on iPhone, iPad and macOS, Chrome, Firefox and Samsung Internet.
  Every other browser is **best effort**: it either works or each affected feature says, in a
  fixed sentence, why it is off here. Nothing is left as a silent, stuck button.
- **Floor**: features that are *Baseline widely available*; there is no explicit Firefox ESR 115
  commitment (older engines get the CSS fallbacks below where they understand `@supports`).
- **Feature detection only**: one pure probe in `app.js` (`browserCapabilities()`) checks
  `PublicKeyCredential`, the service worker, `PushManager`, `Notification`, `EventSource`,
  streamed `fetch` bodies, `createImageBitmap` and the home-screen display mode. The page never
  reads the User-Agent (not even for wording) and the server never reads `User-Agent` either.
  The flags only hide or disable controls in the page: every server check (identity headers,
  CSRF, `Origin`, `Sec-Fetch-Site`, passkey user verification, web session) is the same for every
  browser, so a capability flag can never open a server path.
- **No polyfill, no CDN, no framework, no bundler**: the CSP is unchanged and the asset set is
  the thirteen embedded files (the eleven of this policy, `scene.js`, which draws the page and its
  start-up, and the font, GitHub #921); per-feature messages only (no "this browser" panel).

What each feature does when the browser lacks it:

| Feature | Needs | Without it |
|---|---|---|
| Status, live updates, **Lock now** | `fetch`; `EventSource` for live updates | Without `EventSource` the page fetches the status every 15 s instead (no battery line). Lock never depends on passkeys. |
| Sign-in, **Unlock the PC**, *Add a passkey*, camera, ring, position, lost mode, disarming and the number of the alarm | WebAuthn (`PublicKeyCredential`) | The buttons stay off with "This browser cannot use passkeys, so sign-in, unlock, the camera view and every other protected action are off here". When the PC asks for a session (`rp_id` configured, GitHub #751) no session can be opened either: the page then shows the state of the PC and offers no action, with the same sentence. A cancelled or timed-out passkey check shows a fixed sentence, never the browser's own error text. |
| Notifications | service worker, `PushManager`, `Notification` | iPhone or iPad outside the home-screen app: "On iPhone and iPad, notifications only work in the home-screen app: tap Share, then Add to Home Screen, …"; no service worker (private window): "Notifications need a service worker, which this window does not allow …"; other browsers: the existing "this browser does not support them" sentence. |
| Notifications, at subscribe time | a working push service the PC accepts | Permission refused: "Notifications are blocked …"; no push service or subscribe refused (Brave with Google push off, Chromium builds without Google keys): "This browser has no working push service: in Brave, turn on Use Google services for push messaging; …"; an older subscription in the way: "reload the page, then enable notifications again"; the PC's `unsupported_push_service` (Edge on a computer, `*.notify.windows.com`): "The PC does not accept this browser's push service (Edge on a computer, for example) …", and the refused subscription is dropped again. The whole tap ends within 10 s of the permission answer. |
| Live camera view | streamed `fetch` (`ReadableStream`, `AbortController`), `createImageBitmap` | No start button: "This browser cannot show the live camera view (no streamed download or image decoding) …". |
| Styling | `:has()`, container query units, `dvh` | `@supports not selector(:has(*))` repeats the status dot colours and the feedback spacing on hooks set by `app.js`; `@supports not (container-type: size)` sizes the portrait camera canvas with percentages and viewport units; `100vh` precedes `100dvh`. |

Compatibility matrix. "OK (row)" is verified on hardware by that row; "Expected (row)" is the
design target, pending the owner's hardware row; "Message" means the feature is not possible
there and the page says why. Automated cross-engine runs (Playwright) are a separate follow-up.

| Browser | Page + live status + lock | Passkey sign-in / unlock | Notifications | Live camera |
|---|---|---|---|---|
| Safari, iPhone/iPad home-screen app (iOS 16.4+) | OK (RMC43, RMC88) | OK (RMC43, RMC44) | Expected (RMC74, RXB12) | Expected (RLC16) |
| Safari in a tab, or any other iOS browser (all WebKit) | OK (RMC43) | OK in Safari (RMC43); Expected elsewhere (RXB12) | Message: home-screen app needed (RXB12); Add to Home Screen also works from other iOS browsers on iOS 16.4+ | Expected (RXB12) |
| Safari macOS 13+ | Expected (RXB13) | Expected (RXB13) | Expected (Apple, RXB13) | Expected (RXB13) |
| Chrome desktop and Android | Expected (RXB14, RAN12) | Expected (RXB14, RDB10) | Expected (FCM, RXB14) | Expected (RXB14) |
| Firefox desktop | Expected (RXB15) | Expected; platform passkeys depend on the OS (RXB15) | Expected (Mozilla, RXB15) | Expected (RXB15) |
| Firefox Android | Expected (RXB16) | Expected (RXB16) | Expected (Mozilla, RXB16) | Expected (RXB16) |
| Samsung Internet | Expected (RXB17) | Expected (RXB17) | Expected (FCM, RXB17) | Expected (RXB17) |
| Brave desktop / Android | Best effort (RXB18) | Best effort (RXB18) | Message until *Use Google services for push messaging* is on (desktop, RXB18) | Best effort (RXB18) |
| Edge desktop | Best effort (RXB19) | Best effort (RXB19) | Message: push service not accepted, out of scope (section 9, RXB19) | Best effort (RXB19) |
| Edge Android, Opera, Vivaldi, DuckDuckGo, other WebViews | Best effort | Best effort (WebAuthn in a WebView is up to the app) | Best effort (expected FCM where available; else a message) | Best effort |
| Any private / incognito window | Expected (RXB20) | Expected with synced passkeys (RXB20) | Message (RXB20): blocked permission (Chrome) or no service worker (Firefox) | Expected (RXB20) |

Notes:

- **iPhone and iPad**: Web Push exists only in the home-screen app (iOS/iPadOS 16.4 or later).
  Every iOS browser is WebKit; since iOS 16.4 *Add to Home Screen* is also offered by third-party
  browsers. Safari and the home-screen app keep separate cookies (section 7).
- **Edge on a computer** subscribes through the Windows push service (`*.notify.windows.com`),
  which is not in the push allowlist: notifications are out of scope there (section 9); every
  other feature is best effort.
- **Brave** desktop needs *Settings → Privacy and security → Use Google services for push
  messaging*; without it the subscribe is refused and the page says so.
- **Private windows**: Chrome incognito refuses the notification permission, Firefox private
  windows have no service worker; status, lock, passkey sign-in (synced passkeys) and the camera
  view still work.
- **Browser secure DNS** (Firefox DNS-over-HTTPS, Chrome or Edge *Use secure DNS*) can bypass
  MagicDNS, so a tailnet-only `*.ts.net` name does not resolve and the page cannot load at all
  (section 7). The Funnel name is public and is not affected.

**Owner hardware checks** (matrix rows, pending; agents never install, enable or restart units):
RXB12 iPhone: Safari tab and one third-party iOS browser show the home-screen sentence for
notifications, the home-screen app subscribes; RXB13 Safari macOS: page, passkey, notifications,
camera; RXB14 Chrome desktop and Android; RXB15 Firefox desktop: notifications (Mozilla), the
private-window sentence, the secure-DNS note; RXB16 Firefox Android; RXB17 Samsung Internet;
RXB18 Brave: the push-service sentence, then a working subscription once the Google push setting
is on; RXB19 Edge desktop: page, passkey and camera work, *Turn on notifications* shows the Edge
sentence and nothing stays subscribed (`soos-remote push list` unchanged); RXB20 a private
window (Chrome incognito and Firefox private): the matching push sentence while status and lock
keep working.

**Automated cross-engine bench** (GitHub #464, PR 2 of #355; advisory): `tests/browser` runs the
page on Chromium, Firefox and WebKit with Playwright, through `scripts/remote_browser_tests.sh`
(the official Playwright image pinned by digest, the npm lockfile with integrity hashes, the
tests in a container with no network). The pages come from the loopback-only README fixture
server of `tests/fixtures` (synthetic scenes, fixed clock), never from a real companion or the
owner's data. It covers the sign-in screen (RPW1); the state, the battery, the attempts and the
offline periods (RPW2); the tour shown once and again with blocked site data (RPW3);
motion under `prefers-reduced-motion` (RPW4); and the per-feature messages when WebAuthn,
`EventSource`, push or the service worker is removed before the page loads (RPW5). Every test
also fails on an uncaught page error. The Linux WebKit build of Playwright has no
`navigator.credentials`, so on WebKit the page shows the passkey sentence by itself; the
positive sign-in test gives it a stub that never answers a ceremony. Not covered yet: the real
`soos-remote` binary behind a test TLS proxy, its CSP header, passkey ceremonies (CDP virtual
authenticator), push delivery and mobile emulation. The CI job is advisory
(`Docs/CI_CD_AND_SECURITY.md`); the owner hardware rows above stay the evidence for real
browsers and devices.

## 2j. Offline history and back-online notifications (off by default, on after `scripts/setup.sh`)

ADR 2026-10-13 "Offline History and Back-Online Push Notifications in `soos-remote`" (GitHub #376,
tier 1 of #359 Part B). The PC cannot report its own disappearance while it is offline, so this
feature reports **after the fact**: it records when the PC was offline and, once the PC is online
again, sends one notification to the phone. A real-time "PC stopped responding" alert needs an
observer outside the PC (tier 2 watchdog and tier 3 Android heartbeat, later PRs).

**Enable** in `remote.toml` (the one-command setup of #362 will write both keys):

```toml
push_notifications = true   # required; the service refuses to start (exit 78) otherwise
offline_alerts = true
```

Turning push notifications off later means turning `offline_alerts` off as well.

**What is recorded**: at most 32 intervals (the oldest is dropped), in `remote-network.json` next
to the passkey store (`0600`, at most 8 KiB, `O_NOFOLLOW`, owner-checked, written under `flock`
through a temp file, `fsync` and `rename`). Each interval has a start and an end time, a duration,
and one of four reasons:

| Reason | Meaning | Notification |
|---|---|---|
| `network_lost` | NetworkManager reported no usable connection (state disconnected, connecting or asleep, or connectivity `NONE`) | yes |
| `wifi_disabled` | the same while the Wi-Fi radio was switched off (`WirelessEnabled = false`) | yes |
| `sleep` | the PC was suspended or hibernated | no (recorded only) |
| `shutdown_or_crash` | the previous run ended in a system shutdown, a crash or a power loss | yes |

A captive portal (`PORTAL`) or limited connectivity (`LIMITED`) counts as online. Intervals
shorter than 30 s are not recorded (Wi-Fi roaming, DHCP renewal, the reconnection right after a
resume).

**How it watches, read-only**: every 5 s the service asks the D-Bus bus driver whether
NetworkManager is running (`NameHasOwner`, which never starts a stopped service) and, if it is,
reads three properties of the NetworkManager manager object with `Properties.Get`: `State`,
`Connectivity` and `WirelessEnabled`. It installs no signal match, calls no NetworkManager method
that changes anything, and reads no connection, access-point or device object. A suspend shows as
the gap between `CLOCK_BOOTTIME` (which keeps counting during a suspend) and `CLOCK_MONOTONIC`
(which stops). Durations within one boot come from `CLOCK_BOOTTIME`, so a clock correction after
reconnecting does not change them. On a clean stop the service reads logind's
`PreparingForShutdown` once:

- `false` (a logout or `systemctl --user restart`) writes the marker `stopped`, so the next start
  records nothing.
- `true`, or a failed read, writes `shutdown`.

A run that ended without any marker (crash or power loss) is found at the next start through its
last heartbeat (written at most once a minute). In both cases the next start records one
`shutdown_or_crash` interval. Hosts without NetworkManager (iwd-only, systemd-networkd) record
`sleep` and `shutdown_or_crash` only; the page says so.

**The notification** goes through the existing sender on its own topic (the opaque value derived
from the kind name `soosonline`, section 2d), so it never replaces
an undelivered failed-password alert. It shares the alert budget: at most one notification per
30 s and 20 per hour across both kinds. It is sent only once NetworkManager reports the PC online
again, or after 60 s without any NetworkManager reading. The text uses a fixed vocabulary, for
example "Your PC is back online — Offline for 12 min (network lost)" or "Offline 3 times, latest
for 2 h 5 min (Wi-Fi turned off)". With `push_previews = "generic"` the lock screen shows only
"Update from your PC — Open soos for details". The clock times stay inside the encrypted payload,
and the page shows them in the phone's time zone. A notification whose delivery keeps failing is
retried after 5 s, 30 s, 2 min and 10 min, then dropped; the history keeps the interval.

**Privacy**: no SSID, BSSID, IP address, MAC address or location is ever read, stored, logged,
sent or shown. Only reasons and times are kept. A "network changed" notification is not provided,
because it would need connection objects whose properties include the network name. The only
exception in the whole companion is the opt-in, on-request **Locate this PC** of section 2p
(ADR 2026-12-12 "Locate the PC on Request From the Phone: a Narrow Exception to the No-Location
Rule"): the offline history itself still never reads a location.

**Page**: the thread of the tab Activity (`GET /api/offline`, the visibility of `/api/alerts`)
holds the 10 newest intervals with start, end, duration and reason, each at its time of the day.

**Owner hardware checks** (matrix rows ROA12–ROA14):

- ROA12: turn Wi-Fi off for more than a minute, then on again. The phone receives one back-online
  notification, and Activity shows "Wi-Fi turned off".
- ROA13: suspend the PC, then resume it. Activity shows "Asleep", and no notification
  arrives.
- ROA14: hard power-off, then boot. At the next start, "Shut down or crashed" appears and one
  notification arrives.

## 2k. Feature tour and guide (phone web app)

ADR 2026-10-17 "Phone Onboarding Tour in the `soos-remote` Web App and Its Single Storage
Exception" (GitHub #414, PR 2 of #363; the soos desktop app tour is PR 1, `Docs/GUI_APPLICATION.md`), amended by ADR
2026-12-25 "New Interface of the Phone Page" (GitHub #921): a tour of four short pages, and the long texts in a guide.

- **The tour.** It opens once on its own, in a sheet: on the first visit over the tailnet, or right after the
  first passkey sign-in over Funnel; never over the sign-in screen, never after a pairing link, and after the start-up.
  Four pages, "Next", "Skip", then "Start" and "Close"; Escape closes it. **Discover soos** in the tab Settings opens it
  again at any time.
- **The guide.** **What each function does**, in the tab Settings: Phone companion, Battery level, Remote
  lock and unlock, Find my PC, Internet access, Failed-password history, Push alerts, Live camera
  view, Offline alerts. The six features the PC tour also covers keep its exact titles, explanations
  and "Off:" lines (`crates/gui-onboarding/src/onboarding.rs`). Each one says where to turn the feature
  off: **Settings** in the soos desktop app where it has a switch, otherwise the exact `remote.toml` key,
  always with the keys that depend on it (for example `push_notifications = false` together
  with `offline_alerts = false`, `allow_funnel = false` together with `camera_view_funnel =
  false`), because `soos-remote` refuses a file that leaves a dependent
  key on (exit 78). **Show it** opens the tab of the function, when the page shows it.
- **What they never do.** They switch nothing on their own, make no request and show fixed
  English text only: no server data (alert counts, devices, battery level, camera state) and no
  user data. Their text is in `index.html` and `app.js`; no inline style, CSP unchanged.
- **What the browser stores.** The only storage of the web app, a narrow exception approved by
  the owner on 2026-10-17 (#363): one `localStorage` key `soos-remote-tour-v1` whose only value
  is the fixed word `seen`, written when the tour is closed. It holds nothing personal and is
  read and written only by one guarded helper in `app.js`; clearing the site data of the page
  shows the tour again. When the browser blocks site data (some private windows, "block all
  cookies"), the tour simply opens on every visit and closes as usual, without an error.
- **Android app.** The Android app shows this web app (section 2o), so it shows this same tour.

Matrix rows PTR1–PTR11; invariant `remote_tour_contract`.

## 2l. Revocation and incident response

What each lever stops (the `soos-remote` commands run on the PC as yourself, never with `sudo`):

| Lever | Stops | Does not stop |
|---|---|---|
| `soos-remote sessions revoke-all` | every Funnel web session (a stolen session cookie included) at its next request or keep-alive; the passkeys stay registered, so you sign in again with yours | a thief who also holds a passkey (remove it with `passkeys remove N`); tailnet callers |
| `soos-remote passkeys remove N` | unlock and camera view with that passkey on every path, and the Funnel sessions it opened | tailnet status and events of a phone still on the tailnet (locking needs a web session there, which a passkey opens, GitHub #751) |
| `allow_unlock = false`, then `systemctl --user restart soos-remote` | every remote unlock | Funnel sign-in, status, lock and the camera view |
| `allow_funnel = false` (with `camera_view_funnel = false`), then a restart | every Funnel request (`403`) | tailnet callers |
| `systemctl --user disable --now soos-remote` | everything the companion serves | nothing of the companion keeps running |
| `tailscale funnel --https=443 off` on the PC | the public address | tailnet callers |
| Tailscale admin console: the PC loses its `funnel` attribute, or the PC node is removed | the public address (the PC node also leaves the tailnet when removed) | nothing on the PC itself |
| Tailscale admin console: the phone is removed | that phone's tailnet access | Funnel: the phone still signs in with its passkey |
| `sudo touch /etc/soos/disabled` (kill switch) | face PAM, presence auto-unlock, and the `soos-remote` remote unlock and camera view on every path (no restart; a running view ends within 5 s) | `soos-remote` sign-in, status, events, lock, alerts and push |
| `[preview] remote_view = false` in `/etc/soos/daemon.toml`, then `sudo systemctl restart soos-daemon` | the camera view, whatever `remote.toml` says | remote unlock |

The kill switch `/etc/soos/disabled` refuses remote unlock and the camera view but does not stop
`soos-remote` itself (sign-in, status, lock, alerts and push keep working): stop the user unit
as well when you want every remote path closed. After any change from away, check from a device on mobile data
(VPN off) that `https://<pc>.<tailnet>.ts.net` no longer answers, or answers `403`.

### Lost or stolen phone

1. **From away** (no access to the PC): in the Tailscale admin console, remove the `funnel`
   attribute granted to the PC in the tailnet policy file (or, as a last resort, remove the PC
   node, which also cuts your own access), and remove the phone from the tailnet. Removing the
   phone alone does nothing for Funnel. Erase or lock the phone through its vendor service, so
   that its screen lock (the passkey's user verification) cannot be guessed at leisure.
2. **At the PC**: `soos-remote passkeys list`, then `soos-remote passkeys remove N` for the
   phone's passkey (the list shows only the registration time and a fingerprint: when you
   cannot tell which one it is, remove all of them); `soos-remote push list`, then
   `soos-remote push remove N` for the phone's notification device; turn `allow_unlock` and
   `allow_funnel` off until you have a new phone, or stop the unit.
3. Read what happened: `journalctl --user -u soos-remote` shows one line per accepted Funnel
   login, unlock request and passkey registration (section 2, last rule).
4. Register the new phone with `soos-remote enroll-code` over the tailnet (section 2b).

### Session cookie copied, passkeys safe

When only a web session may have leaked (a shared or borrowed browser, a copied cookie, a
`remote login accepted` line in `journalctl --user -u soos-remote` that you do not recognise) but
every passkey is still under your control, run `soos-remote sessions revoke-all` on the PC. Every
Funnel web session ends at its next request or keep-alive, the journal shows one
`web sessions revoked ended=<n>` line, and you sign in again on your phone with your passkey; no
passkey is removed and no new registration is needed (GitHub #749).

### Compromised passkey account

A passkey synced through iCloud Keychain or Google Password Manager is on every device signed in
to that account. If the account is compromised, or a device you no longer control is signed in to
it, treat every passkey of the PC as exposed: at the PC remove all of them
(`soos-remote passkeys remove N` until `soos-remote passkeys list` is empty), turn
`allow_unlock` and `allow_funnel` off or stop the unit, check `soos-remote push list` for unknown
devices, secure the account with the provider's recovery procedure, and only then register a
new passkey.

### Lost or stolen PC
**Phone and PC both lost.** Sign in to the PC's Funnel address from any other device that holds the
synced passkey (a laptop or tablet signed in to the same iCloud Keychain or Google Password Manager
account) and press Lost mode there (below); it needs `allow_funnel` and the PC online. If no device holds the
passkey, the opt-in dead-man rule (`[lost_mode] auto_arm_after_hours` in `/etc/soos/daemon.toml`) is the
only automatic protection: it arms lost mode after that many hours without an owner sign-in.

**When you get the PC back**: sign in with your password, check with `soos-admin lost-mode status`,
then run `sudo soos-admin lost-mode clear` while `soos-daemon` runs; face, presence, tap, key and remote
unlock work again at once. Then review `soos-remote passkeys list`, `soos-remote push list` and the companion journal
(`journalctl --user -u soos-remote`) for anything you did not do while the PC was away.

Before you leave the PC unattended, arm the **intruder alarm** (section 2n) from the soos desktop app: a
thief who types wrong passwords on the lock screen makes it ring at full volume.

The PC holds the passkey **public** keys only (no phone can be impersonated with them), the push
key and the notification devices of your phones (`remote-push.json`), and, under
`/var/lib/soos`, the face templates encrypted with `master.key`, which sits on the same disk:
without full-disk encryption treat the templates and evidence snapshots as readable by the
thief (a face cannot be changed like a password). In the Tailscale admin console remove the PC
node. On each phone delete the passkey registered for the PC's address from the password
manager, remove the home-screen web app or the Android app, and turn notifications off for the
PC's address, since the push key on the PC can still send notifications to your phones. Change
the passwords of the accounts that used the PC. With `locate = "on_request"` (section 2p) the
phone can ask the PC for its position while it is on and online: **report a theft to the police
and give them the position; do not go there yourself** (some countries regulate locating a
device that someone else is using, and a thief may be dangerous). If the PC is still online, arm **Lost mode** from
the phone first (section 2m): it locks the PC and leaves only the password, even across reboots, until root clears it.

## 2m. Lost mode from the phone (security review 2026-11-10, PPHY-02 / GitHub #570)

When you learn that the PC is in someone else's hands, **Lost mode** (a button of the phone web
page, next to Lock and Unlock) puts the PC in the safe state "password only": face `Auth`,
presence, tap, security key and the **remote unlock** are refused (`Docs/DAEMON.md` `[lost_mode]`).

- **It locks every local session within a second** and **survives a reboot** (GitHub #908).
- **Only what opens a session is refused**: ring, intruder alarm, locate, Lock, alerts, push and status
  work as before, and the lock stops no ring or alarm. Unlock answers `403 unlock_disabled`.
- **Arming needs a fresh passkey assertion**, like unlock and the camera view: the page asks
  `POST /api/auth/lost-mode/options` for a challenge of its own purpose (`lost-mode`, 120 s,
  single use, never accepted by the unlock or camera routes, and an unlock or camera assertion is
  never accepted here), then `POST /api/lost-mode` with the assertion (user verification
  required). It works on the tailnet and over Funnel with a signed-in session, and shares the
  5-failures lockout of unlock. Funnel arming is allowed because it can only add a restriction.
- **It is not gated by `allow_unlock`, `allow_lock`, `allow_lock_funnel` or the kill switch**: a PC that never
  allows remote unlock can still be put in lost mode. It needs `rp_id` (passkeys configured).
- **The companion cannot write `/run/soos`**, so it asks the daemon over its socket with
  `RequestKind::LostMode` (the owner's own UID; the daemon peer must be root; the reply must be
  fresh and bound to the request). The answer is `202 lost_mode_armed` only when the daemon
  confirmed; any failure (daemon down, refusal, timeout) is `503 unavailable`, never "armed".
- **Audited**: one `WARN remote lost mode requested path=… credential=…` line per accepted
  request (the 8-hex credential fingerprint of `soos-remote passkeys list`), one rate-gated
  `WARN remote lost mode refused path=…` line per rejected or locked-out request, and the
  daemon's own `warn` line when the latch transitions to armed. No identity, challenge or
  session id is logged.
- **There is no way to clear it from the phone, by design**: no route, verb or path clears lost
  mode, so a stolen session, phone or passkey can only ever add a restriction. It is cleared on
  the PC, as root: `sudo soos-admin lost-mode clear` (check with `soos-admin lost-mode status`).
  A reboot does not clear it.
- The Android app is this web page (section 2o), so it has the same lost-mode action.

What it does not do: it does not stop a thief who knows the password, and does not report anything
when the PC is offline (section 1, "after the fact").

## 2m. Find my PC (the ring: `ring`, on after `scripts/setup.sh`)

GitHub #678, ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate",
matrix rows RNG1 to RNG19, invariant `remote_ring_contract`. The phone web app has a **Find my PC**
row in its tab Protect: a volume, set on a drawing of how far the ring reaches (1 to 100 %, default 60 since GitHub #741; 100 % was too loud on laptop speakers), a duration (5, 15, 30, 60 or 120 s, default 30)
and **Ring the PC** / **Stop the ring**. The PC plays one alarm that is generated in code (a
two-part call, a short steady "pi" at 1.6 kHz then a longer "biiiiu" falling from 2.3 to 1.75 kHz, repeating every 0.46 s, with a one-second fade-in; GitHub #743 replaced the earlier PASS-style pattern; no sound file, no temporary file) on its audio output,
at the chosen volume, for at most the chosen time. The Android app and the lock-screen notice
follow in a later pull request; the routes below are the contract they consume.

- **Who may ring.** `ring = true` in `remote.toml` (it needs `rp_id`, exit 78 otherwise; there is no
  separate Funnel key: Funnel follows `allow_funnel`, like remote unlock) and a fresh passkey
  assertion with user verification for **every** start, on the tailnet and over Funnel (where a
  logged-in web session is needed first). The assertion has its own purpose, `Ring`: an unlock or
  camera-view challenge cannot start a ring and the other way round. Stopping needs only an
  authenticated caller (no passkey): a stolen session can stop a ring that you started.
- **Turning it off.** Settings, "Alerts and view", "Make it ring" in the soos desktop app; or `ring = false` in
  `~/.config/soos/remote.toml`, then `systemctl --user restart soos-remote.service`; or `scripts/setup.sh --ring off`. A
  ring in progress ends by itself (and restores the volume) when the service stops.
- **Limits.** One ring at a time; a new ring can start as soon as the previous one ends, with no
  hourly cap (owner decision of 2026-12-10, GitHub #739); every start still needs a fresh passkey
  assertion, and the failed-passkey lockout is shared with remote unlock and the camera view.
  Without a cap, whoever holds a user-verified assertion of your passkey (in practice your unlocked
  phone and your biometrics) can keep the PC ringing; the same person could already unlock it, and
  any signed-in caller can stop a ring. Audit lines: `ring requested path=... credential=...`,
  `ring started`, `ring ended`, `ring refused` (rate-gated); never a volume, a duration, an output
  or a device name. The kill switch `/etc/soos/disabled` refuses a start and stops a running ring
  within a second. A Funnel ring sends your other subscribed devices the activity notice "PC rung
  over the Internet" (section 2d, "Activity notices").
- **What the PC does with the volume.** Before it changes anything it writes the previous level and
  mute of the output it will use to `$XDG_RUNTIME_DIR/soos-ring-restore.json` (mode 0600). It then
  unmutes, sets the chosen volume and plays the alarm; every second it reads the level back and
  sets it again if somebody lowered or muted it. When the ring ends, it first silences the alarm
  and then restores the previous level and mute, on every end path: Stop, the end of the time (the
  supervisor thread enforces it, even when the phone disconnects), an unlock, the kill switch, a
  revoked session, `SIGTERM` (`systemctl --user stop`, logout), a failed start and a crash of the
  supervisor. After `SIGKILL` or a power cut the record is replayed at the next start of the
  service (only when it is at most an hour old, names the same output and passes every check); when a
  restore keeps failing, the next ring is refused (`503 restore_pending`) so that the original level
  is never lost. PipeWire reports one volume per output, so a left/right balance is flattened on
  restore; the PulseAudio family restores each channel.
- **Which output.** The default output, except when it is positively external (Bluetooth, USB, HDMI
  or DisplayPort) and exactly one internal analog output exists: the alarm then plays on that
  internal output (the stream is targeted at it) and nothing else is changed. The default output,
  ports, profiles and the ALSA mixer are never touched. The phone is told `internal_speaker` or
  `default_output`, never a device name.
- **When it stops by itself.** At the end of the chosen time; when the session goes from locked to
  unlocked while it rings (an unlock stops it; a ring started on an unlocked PC is not stopped by
  being unlocked, only by a lock followed by an unlock); when the kill switch appears; when the owner's
  session vanishes; when the Funnel web session that started it is signed out or revoked.
- **Limits you must know.** It cannot override a hardware mute handled in firmware, or an ALSA
  auto-mute of the speakers when the headphone jack is used. With headphones plugged into the PC the
  ring plays in the headphones (the jack and the speakers are two ports of one output, and the ring
  never changes a port), which is why the page says so. A Bluetooth or HDMI default output sends
  the alarm to the internal speakers only when exactly one internal analog output is detected. A
  suspended or offline PC cannot ring (nothing runs; waking a suspended PC is a separate feature,
  #359). The find-my ring is a locator, **not** a theft deterrent or a recovery tool (a thief can
  mute it, plug headphones in, power the PC off or kill the user service); the intruder alarm (2n)
  is a best-effort deterrent with these limits. It never locks or unlocks the session.
- **Tools.** `wpctl`, `pw-cat` and `pw-dump` (PipeWire), or `pactl` and `pacat` (PulseAudio), found only
  in fixed absolute locations (`/usr/bin`, `/run/current-system/sw/bin`, `/usr/local/bin`), root-owned
  and not group or world writable, started with an empty environment except `XDG_RUNTIME_DIR`, a
  deadline and an output bound. `packaging/soos-remote.service` is unchanged: the tools run under
  its seccomp filter, `MemoryDenyWriteExecute` and address-family restriction (`AF_UNIX AF_NETLINK`). The PipeWire family was
  verified on NixOS; the PulseAudio family is covered by recorded outputs only and is unverified on
  hardware; a distribution build of `wpctl` that needs writable-executable memory would fail closed
  (`503 audio_unavailable`).
- **One ring at a time with the intruder alarm** (GitHub #743, Q5). An intruder alarm takes over a
  find-my ring that is playing (the find ring is stopped and its volume restored first, audit line
  `intruder alarm preempted find ring`), and a find-my start during an alarm is refused
  (`409 already_ringing`). `GET /api/ring` shows the alarm ring like any ring, and
  `POST /api/ring/stop` stops it; the alarm then stays armed.

## 2n. Intruder alarm (`intruder_alarm`, off by default)

GitHub #743, ADR 2026-12-10 "Intruder Alarm: Local Lock-Screen Trigger of the Ring Through the New
`soos-intruder` Crate", matrix rows ITA1 to ITA35, crate `Docs/INTRUDER_CRATE.md`. When the alarm is
**armed**, the PC rings at **100 %** for **30 s** at the `intruder_alarm_threshold`-th wrong password
(default 3, 1 to 10) typed on the **lock screen** while the session is locked, or until the session
is unlocked, whichever comes first. The lock-screen **flash** starts at the same moment and outlives
the siren: it lasts until the alarm is disarmed or a successful unlock is observed (part 2b, below).
The alarm plays the same generated tone as the find-my ring (the "pi, biiiiu" call repeating every
0.46 s, `AI/architect_spec_ring_tone_p1.md`). **Disarming never unlocks the PC.** It is the only ring that starts without a passkey: it can only
be caused by failed passwords that journald attributes to a configured lock-screen program.

- **Turning the feature on.** `intruder_alarm = true` in `remote.toml` (it requires
  `password_alerts = true` and `ring = true`; the service refuses to start with exit 78 otherwise),
  optionally `intruder_alarm_threshold = 1..=10`, then `systemctl --user restart soos-remote.service`.
  Setup never turns it on: it carries `intruder_alarm` and `intruder_alarm_threshold` from an
  existing file (section 5), and writes `intruder_alarm = true` only while `ring` and
  `password_alerts` resolve on; otherwise it writes `false` and, when the file said `true`, its plan
  says `intruder_alarm: off (needs ring and password_alerts)`. On NixOS, name the stable lock-screen path of section 2c
  (`/etc/soos/lock-screen/<name>`) in `lock_screen_programs`, or the lock screen is not monitored.
- **Arming.** A separate switch arms and disarms it: the **Intruder alarm** row of the soos desktop app
  (shown only while `intruder_alarm = true`; it writes `remote-intruder-alarm.json` next to
  `remote.toml`, mode 0600, and never touches `remote.toml`; refused when the soos desktop app runs as root),
  and its row in the tab Protect of the phone (section 2e, above). The service reads the file every second. A missing file
  means disarmed; an unreadable file (wrong owner, open mode, symbolic link, too large, malformed)
  also means disarmed and is shown as `state_file: "unreadable"` with the audit line
  `intruder alarm state unreadable`. A file that goes missing or unreadable while armed disarms with
  the audit line `intruder alarm disarmed source=file`, once per transition.
- **From the phone** (part 1c, owner decision D5). Any signed-in caller (tailnet, or Funnel with a
  web session) **arms** with `POST /api/intruder-alarm/arm`: no passkey and no body, allowed under
  the kill switch (the alarm then stays inert). **Disarming** needs a fresh user-verified passkey of
  its own purpose (`IntruderDisarm`: own challenge pools, never valid for an unlock, a ring, the
  camera or lost mode) with the lockout shared with unlock; a malformed body or a rejected
  assertion counts a failure. **Stopping** a ringing alarm needs no passkey: `POST /api/ring/stop`
  (the alarm stays armed and rings again after `threshold` more failures). Every change is
  serialized with the engine: the route re-reads the state file under the same lock, writes it with
  `"by":"phone"`, then steps the alarm, so the engine never reports a phone change as its own. A
  disarm while the alarm rings stops it and waits for the previous volume before it answers
  (`"stopped": true`, plus `"restored": false` when the volume is not back yet); it never stops a
  find-my ring. A disarm that cannot take the lock within 11 s, or cannot save the file, answers
  `503 unavailable` or `503 state_not_saved` **after** its passkey assertion was used: nothing changed,
  the alarm stays armed, and a retry needs a new passkey check.
- **Threshold from the phone** (GitHub #839, ADR 2026-12-14 "Phone-Set Intruder Alarm Threshold").
  The row shows the number in use, **Wrong passwords before it rings** (1 to 10, with − and +), and offers
  to save it only once it was changed. A number that was not saved is never used, not even by arming. Saving takes the disarm posture, because a higher threshold weakens
  the alarm: `POST /api/auth/intruder-alarm/threshold/options` then
  `POST /api/intruder-alarm/threshold` with `{"threshold": N, "assertion": {...}}`, a fresh
  user-verified passkey of its own purpose (`IntruderThreshold`: own challenge pools, never valid for
  a disarm, an unlock or any other action), the lockout shared with unlock, a counted failure for a
  malformed body or a rejected assertion, and the rate-gated WARN `intruder alarm threshold refused
  path=…`. A well-formed request with a value outside 1 to 10 answers `400 threshold_out_of_range`
  before any assertion check: it is not counted and the challenge stays usable. The alarm need not
  be armed, and the kill switch never refuses a change. The value is saved in
  `remote-intruder-threshold.json` next to `remote.toml` (mode 0600, atomic, written only by
  `soos-remote`; `{"v":1,"threshold":N,"changed_unix_ms":…,"by":"phone"}`). **Precedence:** while
  the file is valid, the PC uses the phone value instead of `intruder_alarm_threshold` of
  `remote.toml`; a missing file gives the `remote.toml` value (default 3); an unreadable or invalid
  file (wrong owner, open mode, symbolic link, too large, malformed, a value outside 1 to 10, never
  clamped) gives the `remote.toml` value too, with one WARN `intruder alarm threshold file
  unreadable` per transition. **To go back to `remote.toml`, delete the file**; the service applies
  the deletion within one second (`intruder alarm threshold changed source=remote_toml`), and a hand
  edit of the file within one second as well (`… changed source=file`). `soos-remote` never writes
  `remote.toml`. **Effect on a count in progress:** the change applies to the next failure without a
  restart and never rings by itself; the failures already counted are kept, and a lowered threshold
  that is already reached fires at the **next** lock-screen failure (2 counted, lowered to 2: the
  next failure rings). A ring in progress is untouched; the new value applies after it. No push is
  sent for a change; the audit line is `intruder alarm threshold set source=phone path=…
  credential=<8 hex> threshold=N`. Saving the value already held by a valid phone file answers
  `threshold_unchanged` and writes nothing. A failure to save answers `503 state_not_saved` (the
  page says nothing changed); in the rare case where only the directory sync after the rename failed,
  the file already holds the new value and the next tick applies it with one `changed source=file`
  line. The service reads `remote.toml` once at its start, while the soos desktop app reads it live: after an
  edit of `intruder_alarm_threshold` the two can differ until `soos-remote` restarts.
- **What counts.** Only the `lock_screen` class of section 2c: a wrong password or an attempt while
  `pam_faillock` locked the account. Never `sudo`, the login screen or other services, and never while
  logind says the session is unlocked. The count starts when the session is locked and is reset by an
  observed unlock, by arming, by the end of an alarm, by releasing the kill switch, by session loss
  and by a service start. A partial count also **expires after 10 minutes** without a new lock-screen
  failure (monotonic time, exactly 600 s), which bounds a carry-over when the lock flag sticks (#706).
- **When it stops.** At the end of the 30 s; at an observed unlock; when the alarm is disarmed (the
  GUI switch turned off stops it within a second: the local stop when #706 hides the unlock); when
  the kill switch appears; when the session vanishes; with `POST /api/ring/stop` (any signed-in
  caller). Every stop restores the previous volume (the `soos-ring` guarantee). After an end, failures
  count again: the next `threshold` failures while still locked ring again; failures during a ring are
  ignored.
- **Kill switch.** Arming is allowed while `/etc/soos/disabled` exists, but the alarm stays inert:
  failures never count and a ring stops within a second. The status says `reason: "kill_switch"` and
  the GUI row says "Armed, but soos is turned off on this PC (/etc/soos/disabled)."
- **A lock screen that never says it is locked.** When a lock-screen failure arrives while logind
  says the session is unlocked, the alarm cannot count it: the status shows
  `reason: "lock_state_not_reported"` and the audit line `intruder alarm lock state not reported` is
  written; the next "locked" observation clears it. The owner's quickshell locker sets the hint
  asynchronously, so a typo within about one second of locking can be missed (accepted race).
- **Status.** `GET|HEAD /api/intruder-alarm` (section 6) answers
  `{"enabled","armed","watching","reason","state","count","threshold","remaining_s","state_file"}`;
  `state` is `disarmed`, `watching`, `triggered`, `ringing` or `flashing`, first match wins:
  `disarmed` when not armed, `triggered` or `ringing` while an alarm is in flight, `flashing` after
  the siren while the lock screen still flashes (never together with `engine_failed`, which closes
  the light for good), else `watching`. `remaining_s` is `null` while only flashing. With no
  runtime directory (no `XDG_RUNTIME_DIR`, so no signal file), the status can say `flashing` while
  nothing is drawn: it reports the alarm state (accepted residual; the systemd user service always
  has the variable). `reason` is `null` while watching, else
  the first of `engine_failed`, `kill_switch`, `ring_unavailable` (no audio supervisor),
  `alerts_unavailable`, `alerts_starting`, `lock_screen_not_monitored`, `lock_state_not_reported`.
  It carries no account, no time and no source.
- **Push.** With push on, the phone gets the activity notice of section 2d when the alarm rings or
  fires without being able to ring. Nothing is sent when the flash ends.
- **Flash until disarm or unlock** (part 2b, owner decision 2026-12-12). The siren still stops after
  30 s (or at an unlock, a disarm, `/api/ring/stop`, the kill switch or session loss), but the flash
  that starts when the alarm fires (even when the siren cannot play) **outlives the siren**. It ends
  only when the alarm is **disarmed** (the soos desktop app switch, the phone with a passkey, or deleting or
  corrupting the state file), when a **successful unlock** is observed, or on the kill switch,
  session loss, or a stop or crash of the service; all of these are fail-off. `/api/ring/stop` stops
  the siren but not the flash. **Disarming never unlocks the PC**: the PC stays locked and you still
  type your password. While flashing, the status says `flashing`, the phone says "The sound is over.
  The lock screen flashes until you disarm the alarm or unlock the PC." with only
  **Disarm the alarm** shown, and the soos desktop app row says so too. Re-arm while flashing works as before: the
  next `threshold` failures ring again without interrupting the flash. While flashing the service
  reads logind every second to see the unlock. **Limit (GitHub #706):** when logind does not report
  an unlock (a stuck `LockedHint`), the flash lasts until a disarm; the vignette itself is gone with
  the locker, but disarm from the soos desktop app or the phone. The audit line `intruder alarm flash ended`
  marks the end. A find-my-PC ring never starts the flash; one started while an earlier alarm still
  flashes leaves the flash on.
- **Lock-screen vignette** (parts 2 and 2b). While the alarm flashes, the service writes the runtime
  signal file `$XDG_RUNTIME_DIR/soos-intruder-alarm.json`, signal v2
  (`{"v":2,"flash":true,"since_unix_ms":…,"refreshed_unix_ms":…,"until_unix_ms":…}`, wall-clock ms,
  mode 0600, atomic, a planted symbolic link replaced and never followed, no fsync on the runtime
  tmpfs), refreshes it every 10 s (`refreshed_unix_ms`, `until_unix_ms = refreshed + 35 s`), and
  clears it (`"flash":false`) when the flash ends: an unlock, a GUI or phone disarm, the kill switch,
  a vanished session, a service stop (even when the engine had to be aborted) and an engine that
  gave up. It also clears it at every service start while the alarm is configured (crash recovery).
  Only the intruder alarm writes `flash: true`; a find-my-PC ring never starts it. A quickshell locker draws a red edge vignette with a transparent centre from it,
  strobing like `soos_intruder::strobe`, with the documented snippet of `Docs/LOCKSCREEN_WIDGET.md`
  section 12. **Photosensitivity:** the strobe flashes at about 8.3 Hz inside a burst, above the
  WCAG 2.3.1 threshold of 3 flashes per second; `SOOS_REDUCE_MOTION=1` in the locker's environment
  gives a 1 Hz pulse instead (the strobe stays the default, owner decision Q9). Limits: the signal is
  live only within `[refreshed − 1 s, min(until, refreshed + 35 s))`, so a stale file (a crash, a
  SIGKILL, a frozen service, a power loss) stops within 35 s of the last heartbeat and a same-uid
  forged file shows the vignette for at most 35 s per write; without the alarm configured only that
  expiry clears a stale file. The vignette can outlast a disarm or an unlock by about 1 s (an end
  learnt on the next tick), plus up to 1 s when the locker lost its file watch. After a suspend the
  vignette pauses until the next heartbeat (at most one tick). A v1 snippet (it tested `v` 1) shows
  nothing with a v2 file: update the snippet of section 12. A write failure never changes the alarm (sound, push and status go on) and gives
  one rate-gated `intruder alarm light failed` line. Other lockers (`Docs/LOCKSCREEN_WIDGET.md`
  section 13, GitHub #743 part 4): hyprlock shows the same vignette as a 0.5 Hz blink (1 s on,
  1 s off, below the WCAG 2.3.1 threshold; hyprlock cannot show the strobe) through
  `soos-lockstatus --alarm-frame`; `soos-lock-widget` (swaylock-plugin) is planned to draw the
  strobe itself; `soos-lockstatus --watch --alarm` reports the signal to other adapters.
- **Room lights** (part 3, optional separate service `soos-lights`, `Docs/LIGHTS_CRATE.md`).
  **Photosensitivity:** it strobes the room lighting red with its own table
  (`LIGHTS_STROBE_STEPS`): a 300 ms cycle inside a burst (3 flashes of 150 ms, 150 ms apart,
  the third ending at 750 ms, then 750 ms dark, a 1.5 s period), at most three flashes in any one second, at the WCAG 2.3.1 general
  limit, but a large saturated-red flash for everyone in the room; `SOOS_REDUCE_MOTION=1` (NixOS `services.soos.lights.reduceMotion`) gives a 1 Hz
  pulse, `lights.toml` can set `pulse` or `steady` per device, and a device whose flash mode
  auto-saves to its firmware is always held steady. The user unit `soos-lights.service` reads the
  same signal file and, while it is live, drives every device of the local OpenRGB SDK server
  (`services.hardware.openrgb`, loopback only, a listener owned by root): per-LED devices strobe
  in step with the vignette, Static-only devices pulse at 1 Hz, devices without LEDs are skipped.
  It has the same flash lifetime as the vignette (a forged or stale file at most 35 s after its
  last refresh). Before the first change it writes a 0600 restore record, and at the end (an
  unlock, a disarm, the expiry, a service stop) every device gets its previous mode and colours
  back; after a crash the next start replays the record within one hour. It is installed
  disabled and never enabled by `scripts/setup.sh`; `soos-remote` itself opens no IP socket (`AF_UNIX AF_NETLINK`).
  Since Part 5 it also blinks a white keyboard backlight that UPower exposes (beside the OpenRGB
  devices unless OpenRGB drives a laptop-type device, or alone without OpenRGB) and puts its
  level back afterwards (`Docs/LIGHTS_CRATE.md` section 11).
- **Audit lines.** `intruder alarm armed source=pc`, `… disarmed source=pc`, `… disarmed
  source=file`, the phone lines `intruder alarm armed source=phone path=tailnet|funnel` and
  `intruder alarm disarmed source=phone path=… credential=<8 hex>` (attributed, written after the
  change), the rate-gated WARN `intruder alarm disarm refused path=…` (a lockout or a counted
  disarm failure), `intruder alarm triggered`, `… ring started`, `… ring failed`, `… ring ended`, `… flash ended`, `… preempted find ring`,
  `… state unreadable`, `… lock state not reported`, `… attempt dropped`, `… engine restarted`,
  `… engine failed`, `… light failed` (rate gated; the vignette signal file could not be written),
  and the threshold lines `intruder alarm threshold set source=phone path=… credential=…
  threshold=N`, `… threshold changed source=file|remote_toml threshold=N`, `… threshold file
  unreadable` and `… threshold refused path=…`; never an account, a typed text, a path, a volume or
  a device.
- **Robustness.** The engine runs beside the other tasks; a panic restarts it after one second with
  its state kept, and five panics within a minute stop it with the visible reason `engine_failed`
  (restart `soos-remote` to clear it). It never stops the rest of the companion.
- **Limits.** It is a best-effort deterrent with the limits of the ring (section 2m): a closed lid, a
  suspended or switched-off PC, a killed user service, headphones or a hardware mute cannot ring; the
  logged-out greeter, other accounts, a TTY or SSH are not covered. A program running as your user can
  produce counted failures (a nuisance alarm, never an unlock) or delete or corrupt the state file (a
  disarm, audited as `intruder alarm disarmed source=file`), like it can edit `remote.toml`.

## 2o. Android app (Trusted Web Activity)

ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install" (GitHub #735).
The Android app shows this web app in Chrome's app mode (a Trusted Web Activity), so everything
the web app does works in it: status, lock, unlock, camera view, Web Push, ring, lost mode and
passkeys. It has two features of its own, both opt-in: a background check that tells you when the
PC is unreachable, and the Bluetooth proximity token (below). Its application id is
`org.soos.remote`; it is sideloaded (no store).

**Install.** Three steps, no JDK, Android SDK or `keytool`:

1. On the PC, run `scripts/setup.sh` (Tailscale login and Funnel, as for the web app).
2. On the phone, install Tailscale and sign in to the same tailnet.
3. On the PC, show the pairing QR code (in the `soos` desktop app: Settings, Phone, **Show the
   code**; in a terminal: `~/.local/bin/soos-remote phone`) and scan it with the phone camera. Chrome
   opens the companion page with the one-time enrollment code filled in: create the passkey,
   then tap **Open in the soos app**. The first time, this downloads `soos-android.apk` from the
   latest GitHub release; open it, allow the install, then tap the link again. The app shows the
   PC's host name and stores it only after you tap **Pair**.

The APK is the release build signed with the project's release key: not debuggable (GitHub
#498), not minified, built reproducibly and signed by the release workflow (`Docs/RELEASING.md`
section 2.7); `soos-android.apk.sha256` next to it gives its SHA-256. Android asks you to allow installs from
Chrome (or your file manager) once; revoke that permission afterwards.

**From setup.** An interactive `scripts/setup.sh` run at the PC does step 3 for you: once the
companion is published it prints the phone steps and runs `soos-remote phone` directly on the
terminal. With the phone connected over USB and USB debugging allowed, it first installs the app
itself (`adb install -r`), only when `adb` and `apksigner` are already installed, the signing
certificate is pinned in `BUILT_IN_ANDROID_CERT_FINGERPRINT`, and the downloaded release APK
matches both its `.sha256` file and that certificate; otherwise it prints one
`[SKIP] android app:` line with the reason and you get the app through **Open in the soos app**
(`Docs/PACKAGING_AND_PROVISIONING.md` §3.0).

**Pairing screen.** The `Open in the soos app` link names the package and carries only the
PC's origin, never the enrollment code. The app accepts only `https://<host>.ts.net` with no
port, path, query or user name, shows **Pair with <host>?** and stores the origin only after
you confirm (also when another PC is already paired). An invalid link stores nothing.

**Pairing from the app (GitHub #899).** An app that is installed but not paired opens on its
pairing screen: three numbered steps, a **Scan the QR code** button and a field for the PC
address. Both lead to the same **Pair with <host>?** confirmation.

- *Scan.* Tap **Scan the QR code** and point the phone at the pairing QR code on the PC. The
  scan screen shows a steady viewfinder over the camera preview: a centred square with rounded
  corners (two thirds of the shorter side of the preview, so it fits portrait, landscape and the
  inner and outer screens of a foldable, and follows a resize), the area around it slightly
  dimmed and "Point the camera at the pairing QR code" under it. It is a guide only: the whole
  camera frame is still decoded, so a code outside the square is read too. The app
  asks for the camera (`android.permission.CAMERA`, approved by the owner on 2026-12-22) only at
  that tap. After **Pair** it opens the page with the enrollment code of that QR code, so a new
  phone creates its passkey in the same flow. Inside the app the code is kept in memory only: while
  the scan and confirmation screens are open, then for at most 60 seconds after **Pair**, until
  the page opens, once. It is never stored, logged or put in a notification, and it leaves the
  app only as part of the address the browser opens.
- *Type.* If you refuse the camera (or the phone has none), the screen says so and the address
  field still works: type `pc-name.tailnet-name.ts.net` (or the same with `https://` in front)
  and tap **Continue**. A typed address carries no enrollment code: sign in with a passkey this
  phone already has, or add one later from a page opened over the tailnet.
- *What the scanner accepts.* Three payloads, all checked by the origin rule above: the
  enrollment address of the QR code (`https://<host>.ts.net/#enroll=<code>`), a bare
  `https://<host>.ts.net` origin, and a `soos://pair?origin=` link. Anything else shows "This is
  not a soos pairing code" and changes nothing.
- *The camera.* Frames are decoded in memory, as QR codes only (dark on light or light on dark,
  so a terminal with a light background works too), by the pure-Java ZXing core
  library (`com.google.zxing:core`, pinned to one exact version and verified by checksum)
  through Android's own camera API. No frame is saved, logged or sent, the scan makes no network
  request, and the camera is released as soon as the scan screen leaves the front. The app uses
  no Google Play Services, ML Kit or CameraX.

The same QR code still works with the phone's camera app (step 3 above); the app opens the page
in the phone's default browser when that browser supports Trusted Web Activities (Chrome, and
Chromium browsers such as Brave), so the web session belongs to that browser.

**When the page comes over Funnel.** The code can create a passkey only from your tailnet, never over the internet. The screen "Link this phone" opens on
every `#enroll=` landing, over Funnel too, whether the phone is signed in or not, with **Open in the soos app**: storing
the PC address in the app grants nothing, so the app can always be paired at once. Adding a passkey stays
tailnet-only. On such a landing the screen says "This page came over the Internet. To link this
phone, connect Tailscale on it, with Tailscale DNS on, then scan the code again." If Tailscale is already connected on the phone, the phone looked the
PC's name up outside Tailscale:

- turn on **Use Tailscale DNS** in the Tailscale app;
- a browser with its own secure DNS (Brave, or "Use secure DNS" in Chrome) can go around
  Tailscale DNS: turn that setting off for the pairing, or use another browser;
- a phone that shares its connection as a hotspot can also resolve names outside Tailscale:
  turn the hotspot off for the pairing.

Then scan again to add the passkey.

**Full screen or address bar.** Chrome opens the app full screen only when the site vouches
for it: `soos-remote` serves `GET|HEAD /.well-known/assetlinks.json` on every install, with the
single relation `delegate_permission/common.handle_all_urls`, the package `org.soos.remote` and
the built-in fingerprint of the released APK (`BUILT_IN_ANDROID_CERT_FINGERPRINT`, the
certificate SHA-256 of the owner's release key since the owner decision of 2026-12-22 on
GitHub #735: `c6f055c6fb07ae6c043d19ea5396d5e7a3898b4a59a32b1cc2226ee254e80f1d`). Chrome checks it through Google's public fetcher,
which reaches a Funnel host only; on a tailnet-only PC the app opens in a Custom Tab with an
address bar, and everything still works.

**Self-built APK.** An optional `[android]` table at the **end of `remote.toml`** replaces the
built-in package and fingerprint (TOML puts every key written after a table header inside that
table, and an unknown key there is refused):

```toml
[android]
package = "org.soos.remote"
sha256_cert_fingerprints = ["AA:BB:...:FF"]   # 1 or 2 entries, upper-case, 32 pairs
```

The table needs neither `rp_id` nor `allow_funnel`. An invalid table stops the service at
start-up with exit status 78; nothing about it is logged. `scripts/setup.sh` never writes this
table and does not carry it over: a `remote.toml` that holds one is saved as
`remote.toml.bak-<UTC>` and rewritten without it (the table of the retired native app named its
own key, which would hide the released app's fingerprint). Add it again by hand after setup if
you sign your own build. The signing key is not a login trust anchor: passkeys run in Chrome
under the web origin; the key only decides which app Chrome shows full screen for this site.
Build your own APK with `scripts/android_build.sh release` (JDK 17 and the Android SDK, or
`nix develop .#android` on NixOS, `Docs/NIXOS.md` section 7) and sign it with your own
dedicated key, never `~/.android/debug.keystore`. The Gradle build needs two properties that the
script passes from `[workspace.package] version` of `Cargo.toml`: `-Psoos.versionName=<version>`
and `-Psoos.versionCode=<major*10000 + minor*100 + patch>` (`scripts/android_build.sh version`
prints both). Without them the configuration stops; in Android Studio add them to the Gradle
command-line options (or to `~/.gradle/gradle.properties` as `soos.versionName=...` and
`soos.versionCode=...`) before syncing.

**PC unreachable alerts (opt-in).** The pairing screen has a checkbox **Alert me when the PC is
unreachable**; Android then asks for the notification permission once. Every 15 minutes (the
Android minimum) the app sends one `GET /api/status` to the paired origin (5 s timeout, no
redirect, system certificates, no cookie). Any HTTP answer counts as reachable, including a
refusal and a `502` from `tailscale serve`; only no answer counts as a failure. Two failures in a
row give one "PC unreachable" notification, the next answer one "PC reachable again". The check
is skipped when notifications are off or the phone has no validated network. Doze and App
Standby defer it, so an alert can come late. To turn it off, block the app's notifications in
the Android settings (the check is then skipped), or pair again from a new `soos-remote phone`
QR code with the box cleared.

**Proximity token (opt-in, Android 12 or later).** ADR 2026-12-12 "Android Proximity Token
Service" (GitHub #682). Long-press the soos icon and open the **Proximity token** shortcut, then
tap **Use this phone as a proximity token**. Android asks for "Nearby devices"
(`BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`) and, on Android 13 or later, for notifications. A
foreground service (`connectedDevice`) then advertises the soos proximity service without the
phone's name and serves the phone's Keystore public key (P-256, in StrongBox when the phone has
one; the private key never leaves the Keystore) to a bonded PC only. The ongoing **soos active**
notification has a **Stop** action; the same screen has **Stop using this phone**. Nothing starts
it but you: it never starts at boot, is never restarted by Android, and stops when Bluetooth turns
off. Pair the PC with it once with `sudo soos-admin proximity pair` (`Docs/PROXIMITY_PAIRING.md`).
The owner approved the four permissions it adds (`BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`,
`FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_CONNECTED_DEVICE`) on #682; it needs no location
permission. Without notifications allowed the service still runs and the screen still stops it.

**CI and dependency verification.** The `Android (release build)` job
(`.github/workflows/android.yml`) runs when `android/`, `scripts/android_build.sh` or the
workflow change, and on every `v*` tag. It is not part of `CI Success`, but
`scripts/pr_loop.sh` blocks a pull request that touches those paths while it fails. With strict
Gradle dependency verification (`android/gradle/verification-metadata.xml`, trust on first use;
an empty component list makes the job generate the file, upload it as
`android-verification-metadata` and fail) it runs the unit tests, lint and the unsigned release
build, checks with `aapt2` that the APK requests only the allowlisted permissions and is not
debuggable, then rebuilds the APK from clean and fails unless both builds have the same SHA-256.
The job summary prints that SHA-256 for the owner's release step. CI never signs or uploads the
APK. To regenerate the metadata after a dependency change, run `scripts/android_build.sh
bootstrap` and review the diff.

**Owner hardware check (matrix ATW9).** On a phone without the app: follow the three
install steps against a Funnel PC; the app opens full screen; lock, unlock and the camera view
work; `adb shell run-as org.soos.remote` is refused (the app is not debuggable). Repeat on a
tailnet-only PC: the app opens with an address bar.

## 2p. Locate this PC (`locate`, off by default)

GitHub #679, ADR 2026-12-12 "Locate the PC on Request From the Phone: a Narrow Exception to the
No-Location Rule", crate `soos-locate` (`Docs/LOCATE_CRATE.md`), matrix rows LOC1 to LOC8, RLOC1
to RLOC12 and LOC-S1 to LOC-S9, invariant `remote_locate_contract`. The phone web app (and the
Android app, which is the same page) has a **Locate this PC** row in its tab Protect. One tap, one passkey check,
one position: the PC asks its location service once and answers the coordinates, the accuracy
radius and the time of the fix to that phone only.

- **Turning it on.** `locate = "on_request"` in `remote.toml` (it needs `rp_id`, exit 78
  otherwise; any other value than `"off"` or `"on_request"` is refused, exit 78), then
  `systemctl --user restart soos-remote`. With the default `locate = "off"` (or no key) both
  routes answer `404` like an unknown path and the companion never opens a connection to the
  location service. **Turning it off**: `locate = "off"` (or delete the line), then restart the
  unit. `scripts/setup.sh` never writes the key.
- **The location service** is GeoClue2 with your distribution's default provider (owner decision
  of 2026-12-12). GeoClue must allow the program: add to `/etc/geoclue/geoclue.conf` (or a file
  in `/etc/geoclue/conf.d/` on GeoClue 2.7 and later)

  ```ini
  [soos-remote]
  allowed=true
  system=true
  users=1000
  ```

  with **your own UID** in `users=` (`id -u`; several UIDs are separated by `;`), then
  `sudo systemctl restart geoclue`. Without it the answer is `locate_denied`. A desktop GeoClue
  agent (GNOME) may also ask you on the PC. `system=true` is needed because `soos-remote` is a
  user service, not an application with a desktop file. **Keep `users=` set**: GeoClue cannot
  verify the `DesktopId` a client announces, so the entry lets *any* program run by a listed
  user that calls itself `soos-remote` read the PC's position without asking. An empty `users=`
  would extend that to every account of the PC, including system services; restricting it to
  your UID limits the risk to programs that already run as you (which could read your files
  anyway).
- **What is sent to whom.** When you tap the button, and only then: GeoClue scans the Wi-Fi
  networks around the PC and sends their **BSSIDs** (the hardware addresses of the access points)
  and signal strengths, from the PC's **public IP address**, to the network location service your
  distribution configured (for example BeaconDB, or Mozilla Location Service on older GeoClue
  releases); that provider answers a position and an accuracy. The position then travels to your
  phone through Tailscale (the tailnet or Funnel), inside the HTTP answer. **Nothing is stored,
  cached, logged or pushed**: no file, no journal line with coordinates, no notification (not
  even "Location request answered"), and the page keeps the position in memory only until the next
  request or sign-out. In `soos-remote` the fix is wiped when dropped, and the answer body and its
  encoded copy are wiped as soon as they are written (best effort: a connection cut in the middle
  of the write, and copies held by the kernel, Tailscale or the phone, are outside its reach); the
  response type's debug output shows the body length only. The journal gets one `remote location request outcome=<word>` line per
  request, with the outcome only (`answered`, `unavailable`, `denied`, `timeout`, `no_fix`,
  `refused`, `rate_limited`, `busy`; refusals rate gated). **The two buttons of the map apps** ("Your position
  goes to the app you choose.") build their address only when you tap one, from the position the page holds in memory
  (six decimals), and hand it to that app, which then learns the position. **Copy** puts the coordinates in the
  clipboard, on a tap only. "Google Maps" is on every phone:
  `https://www.google.com/maps/search/?api=1&query=<lat>%2C<lon>`. The other one is the map app of the phone. On iPhone and iPad (every iOS browser is
  WebKit, which has no `geo:` handler and answered "the address is invalid") it is the Apple Maps
  universal link `https://maps.apple.com/?ll=<lat>,<lon>&q=<lat>,<lon>`, which iOS opens straight
  in the Maps app ("Apple Maps"); on every other platform (Android included) it is "Open in maps", a `geo:<lat>,<lon>?q=<lat>,<lon>`
  link. The page tells them apart with the same feature probe that words the iPhone push hints
  (`"standalone" in navigator`, true for iPadOS in desktop mode too), never the User-Agent. The
  tap is a top-level navigation, not a request of the page: the Content-Security-Policy
  (`default-src 'self'`, `connect-src 'self'`) still forbids the page to load a map, a tile or
  any third-party resource, and `Referrer-Policy: no-referrer` keeps the companion's address out
  of the request to Apple or Google. If a platform has no map app for `geo:`, the coordinates stay shown
  on the page to copy.
- **Who may ask.** A signed-in web session (on the tailnet too, like every state-changing route
  with `rp_id`) **and** a fresh passkey assertion with user verification of its own purpose,
  `Locate` (an unlock, lost-mode, camera or ring challenge cannot locate, and a locate challenge
  cannot unlock). Allowed at any time, not only in lost mode (owner decision of 2026-12-12); it
  works the same way while lost mode is armed. The failed-passkey lockout is shared with remote
  unlock.
- **Tailnet only by default.** Like the camera view (`camera_view_funnel`), both locate routes
  answer Funnel callers `403 locate_tailnet_only` unless `locate_funnel = true` (which needs
  `locate = "on_request"` and `allow_funnel = true`, exit 78 otherwise). Turn it on only if you
  want to locate the PC from a phone that is not on your tailnet; a signed-in Funnel session and
  a fresh passkey assertion are still required.
- **Limits.** One request in flight (`409 locate_busy`), one start per 10 s (`429
  rate_limited`, refused before any challenge is used), and a hard deadline of 15 s for the
  whole fix (`504 locate_timeout`).
- **The offline limit.** The PC answers only while it is **on and online**: a closed lid
  (suspend), a switched-off PC, Wi-Fi turned off from the lock screen or no Internet means no
  answer at all (the request fails on the phone). Without Wi-Fi networks around (or with Wi-Fi
  off but Ethernet on), GeoClue falls back to coarser sources (an IP-based position, city level
  at best) or answers no fix. Indoors in a town the accuracy is typically tens of metres.
- **Legal.** Some countries regulate locating a device that someone else is using. Use the
  position to report the theft to the police, not to recover the PC yourself.

## 2q. Funnel does not answer

`scripts/setup.sh` publishes the companion with Funnel and checks it from outside (ADR 2026-12-18
"Setup Exposes the Phone Companion Through Tailscale"). When the check fails it ends with exit
code 8 and one of these lines:

- `[FAIL] tailscale: the connection is DOWN - run: sudo tailscale up`: the node is offline;
  sign in again, then re-run setup.
- `[FAIL] funnel: stuck`: the public address (`176.58.90.46`, `.63`, `.145` for `ts.net`) accepts
  the connection and closes it at once. Setup reconnects Tailscale once (`tailscale down`, then
  `tailscale up`) when you allowed it; otherwise run them yourself at the PC (never over an SSH
  session that goes through the tailnet), then `soos-admin remote serve-check`.
- `[WARN] funnel: not verified from the Internet`: the name servers or the ingress could not be
  reached from this PC. Check from the phone with Wi-Fi and the Tailscale VPN off: open
  `https://<node>.<tailnet>.ts.net/`.
- `[WARN] companion: … does not answer from the Internet`: Funnel works but the companion does
  not answer; read `journalctl --user -u soos-remote -n 50`.
- No funnel attribute: the tailnet policy must grant `funnel` to the node (admin console, Access
  controls, `nodeAttrs`); HTTPS certificates must be on (admin console, DNS). Until then the
  companion is served on the tailnet only.

Setup never replaces another service on HTTPS port 443 of the node; `tailscale serve status`
shows what holds it. `--no-tailscale` keeps every Tailscale step printed for you to run.

## 2r. Device-bound authentication (`device_bound_actions`, off by default)

Opt-in (GitHub #354, ADR 2026-12-18 "Device-Bound Phone Authentication for `soos-remote`"). A
passkey kept by a password manager (Google Password Manager, iCloud Keychain, Samsung Pass,
Proton Pass) is **synced**: its private key is copied to the manager's cloud account, and the
authenticator reports it with the WebAuthn flag `BE = 1` (backup eligible). A **device-bound**
credential (`BE = 0`) never leaves one authenticator: a FIDO2 security key (USB-C or NFC, the
key of GitHub #817 included) or a platform passkey that the phone reports as not backup
eligible. `remote.toml` can require a device-bound credential for the two most sensitive
actions:

```toml
device_bound_actions = ["unlock", "camera"]
```

- `"unlock"`: `POST /api/unlock` (section 2a); `"camera"`: starting the live camera view
  (`POST /api/camera/start`, section 2f). List one or both; absent or `[]` is the former
  behaviour. An unknown, repeated or differently cased entry, or a value that is not a list of
  strings, refuses the start (exit 78).
- With an action listed, a valid user-verified assertion from a synced passkey answers
  `403 {"result":"device_bound_required"}` on the tailnet and over Funnel. The challenge is
  consumed, the refusal counts as a failure on the unlock limiter (5 within 5 minutes lock the
  caller out), logind is never called and no camera view starts. The page shows the refusal.
- Sign-in, status, lock, alerts, push, the ring, locate, lost mode and the intruder alarm still
  accept synced passkeys: daily use keeps working with the phone's own passkey.
- Running setup again keeps the line. Write it on one line with plain double quotes: a spelling that
  setup cannot carry stops it before any change (exit 2; GitHub #935).
- Whether a credential is device-bound is read from the assertion itself at every use, and must
  match the value stored at registration (an assertion whose flag differs is refused anyway).
- **Enroll two device-bound credentials before turning the policy on** (for example two
  security keys, or a key and a phone that creates device-bound passkeys): they cannot be
  recovered, and with no device-bound credential registered unlock and the camera stay refused,
  never open. Local password unlock at the PC is never affected.
- `soos-remote passkeys list` prints each credential's kind, `kind=passkey-synced` or
  `kind=passkey-device-bound`, with no id or key; the web app's passkey list shows the same
  class (`synced`, `sync_capable` or `device_bound`).
- To enroll a security key: run `soos-remote enroll-code`, open the web app on the tailnet, and
  choose the security key (USB-C or NFC) in the browser's passkey prompt instead of the phone.

The flag is **self-asserted** by the authenticator (attestation `none`), see section 8. The
Android app is a Trusted Web Activity shell (section 2o) with no key of its own: a device key in
the app (Part 2 of #354) is not implemented and needs a new owner decision. A tailnet-only
unlock switch (`allow_funnel_unlock`) was not adopted.

## 2s. History of locks and unlocks (`unlock_history`, off by default)

Opt-in (GitHub #921, ADR 2026-12-26 "`soos-remote` Reads the Lock Every Five Seconds When the Owner Asks for a
History"). It tells a signed-in phone since when the PC is open or locked, when it was opened in the last 24 hours
and, when soos knows it, how. The page that shows it comes in a later step; the route answers already.

```toml
unlock_history = true   # above any [table]
```

Then `systemctl --user restart soos-remote`. To turn it off, set `false` and restart: the history is gone. It needs
`rp_id`: without it the service starts, warns once and keeps nothing, because nobody could sign in to read it.

- **In memory only.** Nothing is written to a file or to the journal. It starts empty with the service and says since
  when it watches.
- **What it reads.** The lock of your session (`LockedHint` of logind) every 5 s, with or without an open page, and
  once right after the PC wakes. With `false` there is no reading, no timer and no question to the daemon.
- **How the PC was opened.** An unlock from the phone page is known here. For a face, an arrival, a tap, a security key
  or a USB stick, the service asks the daemon once per unlock (`Docs/IPC_PROTOCOL.md` section 21). A password is never
  named: soos does not know it for certain. A daemon older than the question writes a line for each one, so it is
  only tried once at the start and every 10 minutes. (A daemon replaced by an older one while the service runs writes one
  line at the next unlock; then only the tries every 10 minutes.)
- **Who can read it.** Only a phone with a web session, on the tailnet too. Reading it does not extend the session.
- **It decides nothing.** Any program of your account can change `LockedHint`: the history is information, never proof.

**What can be missing.** Two changes within 5 s (20 s when readings fail). Everything before a restart of the service,
a logout, or a sleep with the PC open before and after it. More than 32 openings in 24 hours: the oldest leave. A
desktop whose locker never sets `LockedHint` (section 3) shows no event. A login of the same account on a text
console empties the history, and so does its end.

**What can be wrong.** A yes of soos that opened nothing can name an unlock made with a password within the next 10 s.

**What "in memory only" does not cover.** The journal already has dated lines for an arrival, an accepted tap and an
unlock from the phone; that does not change. When your account already uses both its connections to the daemon (the
camera view and another client), the question is refused and the daemon writes its usual line, "Non-Auth message on the
auth-reserved connection"; nothing more is asked for 10 minutes. When the reserved one is taken too, the line is
"Connection limit reached" and can come back at the next unlock. A hibernation image contains the
memory of the service: use an encrypted swap, or no hibernation. While lost mode is on, new unlocks have no method, so a
signed-in phone can suspect it without a new passkey check; an unlock with a method says that it was off then. An allowed tailnet login can still watch `/api/status` live and keep its own list.

**Before going back to an older version,** remove the line: an older `soos-remote` refuses a key it does not know (exit
78).

## 3. Requirements on the desktop

- **`LockedHint` must be set by the desktop.** GNOME, Plasma and niri set it natively;
  swaylock, swaylock-plugin, hyprlock and swayidle never do, and `loginctl lock-session` does
  not either (it only emits the `Lock` signal). On a sway-family desktop a small wrapper must
  call `org.freedesktop.login1.Session.SetLockedHint` with `true` before starting the locker and
  with `false` after it exits, for example through `busctl --system call org.freedesktop.login1
  /org/freedesktop/login1/session/auto org.freedesktop.login1.Session SetLockedHint b true`; the
  complete `swaylock-presence` wrapper is given in `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5 (it
  is the same hint the presence auto-unlock relies on). It runs once per session (`flock -n`),
  leaves the hint alone when a locker of your user already holds the screen (`pgrep -x -u`,
  GitHub #539), and clears the hint on every exit path; an older copy of the wrapper without
  these rules must be replaced (GitHub #517, #539). Without it the page can only ever show `Unlocked`.
  The status is exactly as truthful as `LockedHint`, which any process of the session can set
  (section 8). Check the hint with
  `busctl --system get-property org.freedesktop.login1 /org/freedesktop/login1/session/auto org.freedesktop.login1.Session LockedHint`.
- **The desktop must honour the logind `Lock` signal.** `Manager.LockSession` only emits the
  `Lock` signal on the session; GNOME and Plasma react natively. A sway-family desktop needs a
  `swayidle` `lock` hook that starts the wrapper above, started once from the compositor
  configuration (the `unlock` hook belongs to the presence auto-unlock and is optional here).
  Add the hooks to your idle and suspend locks, never in place of them (details and caveats in
  `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5):

  ```sh
  exec swayidle -w \
      timeout 300 'loginctl lock-session' \
      before-sleep 'swaylock -f' \
      lock 'swaylock-presence &' \
      unlock 'pkill -x -USR1 swaylock'
  ```

  A lock taken by `before-sleep 'swaylock -f'` (suspend) does not set `LockedHint`, so the page
  shows `Unlocked` for it; a remote lock then sends `LockSession`, and the wrapper it starts
  leaves without touching the hint because a locker already runs (GitHub #539). Keep the `-x` (`pkill -x -USR1 swaylock-plugin` for
  `swaylock-plugin`): it makes the `unlock` hook signal the locker only; without it `pkill` also
  kills the `swaylock-presence` wrapper, whose name also contains `swaylock`, which then never
  clears `LockedHint`; the page keeps showing `Locked` for an open desktop and `POST /api/lock`
  answers `409 already_locked`.

  A desktop that ignores the signal yields `202 lock_requested` and no `locked`: the page then
  reports "The desktop did not confirm the lock (LockedHint unchanged)" after 5 s.
- `soos-remote` only looks at the owner's own sessions with `Class == "user"`, `Remote == false`
  and a seat; SSH and other remote sessions are never reported or locked.

## 4. Installation (per user, no root)

**One command.** `./scripts/setup.sh --tailscale-login you@example.com --rp-id <this-pc>.<tailnet>.ts.net`
(run as yourself, not with `sudo`) installs soos and then this companion with Funnel, the camera
view, password alerts, push and offline alerts and the find-my-PC ring on (owner decisions of 2026-10-12 and 2026-10-15,
GitHub #400). Remote unlock and the camera view over Funnel stay off unless `--remote-unlock on` /
`--camera-view-funnel on` is given, the existing `remote.toml` already sets them `true`, or you
answer yes to their own question in an interactive run (default no); a re-run never turns on remote
unlock or the camera view over Funnel when your file leaves them out; any other key your file leaves
out is written on unless its `--<feature> off` option or a missing prerequisite turns it off (for
example `ring`, new in this version); an explicit `false` in your file is kept unless you pass that
key's `--<feature> on` (security review 2026-11-10, GitHub #480; GitHub #678). It writes a setup-managed `remote.toml`
(mode 0600; a key you turned off later, for example in the soos desktop app feature tour, stays off;
a `remote.toml` you wrote yourself is first saved as `remote.toml.bak-<UTC>`, mode 0600, and its
explicit `false` values and the hardening keys `allowed_hosts`
(written as `["<rp_id>"]`), `push_previews`, `battery_status`, `lock_screen_programs` and
`credentials_path`, and the settings `vapid_subject`, `poll_interval_ms` (GitHub #597), `unlock_history` (GitHub #921) and the other keys that the
desktop app writes (`allow_lock`, `allow_lock_funnel`, `camera_view_unlocked`, `camera_max_view_s`, `camera_fps`, `camera_width`, `camera_quality`, `locate`, `locate_funnel`, `device_bound_actions`;
GitHub #920.6) are kept; `device_bound_actions`, `allow_lock`, `allow_lock_funnel` or `camera_max_view_s` in a spelling that setup cannot carry stops it before any change (GitHub #935); but no table, not even an `[android]` override (section 2o); a file setup cannot read entirely keeps every feature off),
runs `scripts/install_remote.sh`, validates the file with `soos-remote passkeys list`, enables
and starts the user units, creates the daemon `[preview]` section when `/etc/soos/daemon.toml`
does not exist yet, and prints the steps below that need your Tailscale account (it runs no
`tailscale` command except `tailscale version`). Details: `Docs/PACKAGING_AND_PROVISIONING.md`
§3.0. The manual procedure follows.

```bash
scripts/install_remote.sh
```

The binary is copied from the cargo target directory the build used: `CARGO_TARGET_DIR`
when set (relative to the checkout when relative), else `target/` of the checkout.

The script refuses to run as root and never calls `sudo`. It builds `soos-remote` (release,
`--locked`), installs the binary to `~/.local/bin/soos-remote`, the user unit
`packaging/soos-remote.service` to `${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/soos-remote.service`,
installs next to it the drop-in `soos-remote.service.d/soos-config-path.conf`, which resets
`ExecStart` and runs `~/.local/bin/soos-remote --config <absolute remote.toml>` (GitHub #533: the
service loads the file the script resolved, not whatever the user manager's own
`XDG_CONFIG_HOME`/`HOME` would name; the packaged unit stays intact; a `HOME` or
`XDG_CONFIG_HOME` with a character other than letters, digits and `. _ / @ + -` is refused before
the build, because `ExecStart=` would interpret it), writes a commented configuration template to
`${XDG_CONFIG_HOME:-$HOME/.config}/soos/remote.toml`
(mode `0600`, **only when absent**, with `allowed_logins = []` so the service refuses to start
until you fill it in; it ends with a commented `# battery_status = true` line, section 2g),
and runs `systemctl --user daemon-reload`. It refuses to write through a `remote.toml` that is a
symbolic link and creates the template without ever overwriting a file. It never enables the
unit and never runs `tailscale`; those are your steps (the tailnet path relies on the same header
stripping as Funnel, so Tailscale 1.102.4 or later applies to `tailscale serve` too; check with
`tailscale version`):

1. Put your Tailscale login in `remote.toml`:

   ```toml
   allowed_logins = ["you@example.com"]
   ```

2. Start the service: `systemctl --user enable --now soos-remote`
   (`journalctl --user -u soos-remote` shows the socket path on start-up).
   *Optional:* `loginctl enable-linger "$USER"` keeps your user manager, and with it
   `soos-remote` and `$XDG_RUNTIME_DIR`, alive while no session of yours is open, so the page
   still answers (`No session`) from the login screen after a reboot (it also keeps the page, and
   its unlock and camera routes when enabled, reachable while you are away). Without linger the
   socket disappears with your last session and comes back at the next login, and nothing is
   monitored or pushed while you are logged out: failed passwords typed at the greeter after a
   reboot, or at a console, reach the page history (section 2c) at your next login but never
   trigger a notification (security review 2026-11-10, #587).
3. Publish the socket on your tailnet:
   `tailscale serve --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock`
   (`--bg` persists the configuration across reboots; `tailscale serve status` shows it).
   *Suggested tailnet policy (defence in depth):* the identity check already refuses every
   login outside `allowed_logins`, but an ACL rule in the tailnet policy file stops anyone
   else from reaching the HTTPS port of your PC at all, for example

   ```jsonc
   {"action": "accept", "src": ["you@example.com"], "dst": ["you@example.com:443"]}
   ```

   (your own identity may reach port 443 of your own devices; adapt the `dst` to a host alias
   or tag if your policy uses them). Keep the default `tailscale serve` HTTPS listener on 443;
   never use `tailscale serve --http` for this socket, and use `tailscale funnel` only on port
   443 together with `allow_funnel = true` and `rp_id` (section 2b).
4. Open `https://<this-pc>.<tailnet>.ts.net` on the phone (the phone must be logged in to the
   same tailnet) and add it to the home screen (iPhone: Safari → Share → **Add to Home Screen**
   → Add; Android: section 2h). The page then opens as a standalone web app with its own icon; it reconnects every
   time it is brought back to the foreground. No App Store, no account, no password.

`scripts/install_remote.sh --uninstall` stops and disables the unit and removes the binary,
the unit and its `soos-config-path.conf` drop-in; the configuration is kept. To undo step 3 run `tailscale serve reset` (or remove only
this handler with `tailscale serve --https=443 off`; the Internet exposure alone with
`tailscale funnel --https=443 off`): the script prints these commands and the stores it kept
(`remote.toml`, `remote-passkeys.json`, `remote-push.json`; delete them to revoke every passkey),
it never runs Tailscale (GitHub #599). Re-running `scripts/install_remote.sh` to update runs
`systemctl --user try-restart soos-remote.service` after the reload, so a
running companion moves to the new binary at once; a stopped unit stays stopped. The system
uninstaller `scripts/uninstall.sh` does not remove the companion by default: it lists every account
that still has it, prints these steps and exits `2` (GitHub #557). With `--remove-companion` it runs
`scripts/install_remote.sh --uninstall` as each such user (`runuser`, cleared environment), and
`--purge-data --remove-companion` adds `--purge`, which deletes `remote.toml`, its backups and the
`remote-*.json` stores in `~/.config/soos` (a link is removed, never followed). Tailscale is never
changed by either script.

### What `tailscale serve` forwards to the socket (verified)

Verified by the owner on 2026-10-06 with Tailscale 1.102.4 (`tailscale serve --bg unix:`,
tailnet only): `tailscale serve unix:` does **not** forward the original `Host`. A request for
`https://<pc>.<tailnet>.ts.net/api/status` reaches the socket as

```text
GET /api/status HTTP/1.1
Host: localhost
Tailscale-User-Login: <login>
X-Forwarded-For: 100.x.y.z
X-Forwarded-Host: <pc>.<tailnet>.ts.net
X-Forwarded-Proto: https
```

so the service takes the effective host from `X-Forwarded-Host` and requires
`X-Forwarded-Proto: https` on such a request (section 2). A client that sent forged
`X-Forwarded-Host`, `X-Forwarded-Proto` and `Tailscale-User-Login` values reached the socket
with the real ones: Serve overwrites all three. Post-install check, from a logged-in device on
the tailnet:

```bash
curl -sS -o /dev/null -w '%{http_code}\n' https://<pc>.<tailnet>.ts.net/api/status
```

Expected `200`. A `421` means the effective host is not accepted or the transport is not
`https`: see section 7.

### iPhone home screen and Shortcuts

Every option below goes through the Tailscale VPN, so the iPhone must be connected to the
tailnet (the Tailscale app, optionally with *VPN On Demand*). Replace `<pc>.<tailnet>.ts.net`
with the name printed by `tailscale serve status` (the same name Safari shows in the address
bar). If you read it from `tailscale status --json` (`Self.DNSName`) instead, drop the trailing
dot: `Self.DNSName` ends with `.` (`pc.<tailnet>.ts.net.`), and the service refuses a host with
a trailing dot (`421`).

**Web app icon.** Open `https://<pc>.<tailnet>.ts.net` in Safari, then *Share* → *Add to Home
Screen*. The icon opens the page full screen (live status and the *Lock now* button). iOS caches
the home-screen icon: after an icon change (such as the soos brand star of section 2e), remove
the web app from the home screen and add it again to see the new icon.

**"Lock PC" shortcut (one tap, or Siri).** Only without `rp_id`: with `rp_id` configured (every
install made by `scripts/setup.sh`) remote lock needs a web session (GitHub #751, section 2) and
the shortcut is answered `403 login_required`, because Shortcuts cannot run the passkey login;
use *Lock now* in the web app instead (an *Open URLs* shortcut on
`https://<pc>.<tailnet>.ts.net` opens it). Without `rp_id`, in the Shortcuts app, create a
shortcut with:

1. *Get Contents of URL*
   - URL: `https://<pc>.<tailnet>.ts.net/api/lock`
   - Method: `POST`
   - Headers: `X-Soos-Action` = `lock`
   - Request Body: *File*, with no file selected (the documented way to send an empty body;
     the service refuses any request body with `413`, and an empty JSON body `{}` is a body;
     a `Content-Length: 0` header is accepted, so a client that declares an empty body is fine)
2. *Get Dictionary Value* `result` from *Contents of URL*.
3. *Show Notification* with the *Dictionary Value* (`lock_requested`, `already_locked`,
   `no_session`, `rate_limited`, `unavailable`, `forbidden` or `misdirected_request`; any
   other value, or a `421`/`403`, is a configuration problem: see section 7).

Name it "Lock PC", then *Share* → *Add to Home Screen* for a one-tap button. Siri runs it by name
("Hey Siri, Lock PC"). The shortcut passes the CSRF check because it sends the action header and
no `Origin` or `Sec-Fetch-Site` header (the server accepts an absent `Origin`); the identity
still comes from Tailscale, so it works only on a device logged in with an allowed login. If
the shortcut reports an error instead of a notification, the service refused the request
(`403`, `421`, `413`): check section 7 and that the body is empty.

**"Unlock PC" shortcut: no longer possible.** Every unlock now needs a fresh passkey assertion
with Face ID, which only the web page can produce (Shortcuts cannot run WebAuthn). A request
with URL `https://<pc>.<tailnet>.ts.net/api/unlock`, method `POST` and the header
`X-Soos-Action` = `unlock` but no assertion body is answered `403 passkey_required` (or
`unlock_disabled`, or `403 passkeys_not_configured` while `rp_id` is unset; `already_unlocked`
and the other results need an assertion). Replacement: an
*Open URLs* shortcut on `https://<pc>.<tailnet>.ts.net` that opens the web app, then *Unlock
now* and Face ID.

The "Lock PC" and "PC status" shortcuts keep working **on the tailnet only** (VPN on): over
Funnel they get `403 login_required`, because Shortcuts does not share the web app's session
cookie.

**"PC status" shortcut.** *Get Contents of URL* `https://<pc>.<tailnet>.ts.net/api/status`
(method `GET`), then *Get Dictionary Value* `state`, then *Show Notification* (or *Speak Text*).
`state` is `locked`, `unlocked`, `no_session` or `unavailable`; if the request itself fails,
the PC is unreachable (off, asleep, or Tailscale disconnected).

## 5. Configuration (`remote.toml`)

| Key | Required | Default | Bounds / meaning |
|---|---|---|---|
| `allowed_logins` | yes | — | 1..=8 Tailscale logins (`Tailscale-User-Login` values), printable ASCII, compared case-insensitively; empty → the service refuses to start |
| `allowed_hosts` | no | `[rp_id]` when `rp_id` is set, else `[]`; an explicit `[]` accepts any valid `*.ts.net` name (GitHub #597) | 0..=4 DNS names accepted as the effective host (`X-Forwarded-Host`, or `Host`) (lowercased, no port, no scheme) |
| `allow_unlock` | no | `false` | TOML boolean; `true` enables `POST /api/unlock` (section 2a); any other type → refused; without `rp_id` every unlock is refused (a warning is logged at start-up) |
| `allow_lock` | no | `true` | TOML boolean; `false` turns the remote lock off on every path (`403 lock_disabled`, GitHub #607); any other type → refused; kept by `scripts/setup.sh` (GitHub #935) |
| `allow_lock_funnel` | no | `true` | TOML boolean; `false` keeps the remote lock on the tailnet only (`403 lock_tailnet_only` over Funnel); any other type → refused; kept by `scripts/setup.sh` (GitHub #935) |
| `rp_id` | no | absent (passkeys off) | the full node name `<pc>.<tailnet>.ts.net` (lowercased, at least two labels before `.ts.net`, no port, no scheme; a member of `allowed_hosts` when that list is set); the WebAuthn relying party, origin `https://<rp_id>` |
| `allow_funnel` | no | `false` | TOML boolean; `true` accepts `Tailscale-Funnel-Request: ?1` requests (section 2b); requires `rp_id` |
| `credentials_path` | no | `<dir of remote.toml>/remote-passkeys.json` | absolute path of the passkey store, at most 4096 bytes |
| `poll_interval_ms` | no | 1000 | 250..=10000; logind polling cadence **while a stream is open**; out of range → refused, never clamped |
| `password_alerts` | no | `false` | TOML boolean; `true` follows the system journal and shows failed password attempts (section 2c) |
| `lock_screen_programs` | no | `["/usr/bin/swaylock", "/usr/bin/hyprlock", "/usr/bin/gtklock", "/usr/bin/waylock"]` | 0..=4 absolute paths (at most 4096 bytes each, no trailing `/`, no `..`, no control byte, not ending in ` (deleted)`), duplicates removed; the lock-screen programs whose `pam_unix` lines are trusted (section 2c) |
| `push_notifications` | no | `false` | TOML boolean; `true` sends failed-password alerts as Web Push notifications (section 2d); requires `password_alerts = true` and `rp_id` |
| `vapid_subject` | no | `https://<rp_id>` | `mailto:<you>@<domain>` or `https://<host>[/path]`, at most 256 printable bytes, no space, no port, no reserved name (`localhost`, `.local`, `.test`, `.example`, `.invalid`, `.internal`, `.home.arpa`) |
| `push_socket_path` | no | `/run/soos-push/<uid>/push.sock` (system service, listener PID 1; the retired user unit's `$XDG_RUNTIME_DIR/soos-push/push.sock` is no longer tried, GitHub #752) | absolute, at most 107 bytes; the socket of `soos-push-sender`; when set, it is the only socket tried and its listener must run as your uid |
| `push_previews` | no | `"detailed"` | `"detailed"` (source, account, counts) or `"generic"` (fixed text on the lock screen) |
| `camera_view` | no | `false` | TOML boolean; `true` enables the live camera view (section 2f); requires `rp_id`, and the daemon must allow it (`[preview] enabled`, `allowed_uids`, `remote_view`) |
| `camera_view_funnel` | no | `false` | TOML boolean; `true` also allows the view over Funnel; requires `camera_view = true` and `allow_funnel = true` |
| `camera_view_unlocked` | no | `false` | TOML boolean; `false`: a view starts and runs only while the owner's session is locked (`409 session_unlocked`, section 2f, GitHub #595); `true` also allows it while unlocked |
| `camera_max_view_s` | no | `120` | 10..=300; maximum duration of one view in seconds |
| `camera_fps` | no | `5` | 1..=10; frames per second sent to the phone |
| `camera_width` | no | `640` | `640` (source size, at most 640x480) or `320` (2x downscale); any other value → refused |
| `camera_quality` | no | `70` | 50..=85; JPEG quality |
| `ring` | no | `false` | TOML boolean; `true` lets the phone make this PC play an alarm at a chosen volume (the Find my PC section above, GitHub #678); requires `rp_id` (exit 78 otherwise); no volume, duration or Funnel key (the bounds are code constants and Funnel follows `allow_funnel`); `scripts/setup.sh` writes `ring = true` next to `rp_id`, `--ring off` or `ring = false` turns it off, so does the soos desktop app (Settings) |
| `intruder_alarm` | no | `false` | TOML boolean; `true` enables the intruder alarm (section 2n, GitHub #743): armed from the soos desktop app or the phone card, it rings at 100 % for 30 s at the threshold-th wrong lock-screen password while locked; requires `password_alerts = true` and `ring = true` (exit 78 otherwise, checked after `ring`); `scripts/setup.sh` never adds it, carries an existing `true` or `false`, and writes `false` unless `ring` and `password_alerts` resolve on (plan note `intruder_alarm: off (needs ring and password_alerts)` when a `true` is turned off); any other type → refused |
| `intruder_alarm_threshold` | no | `3` | integer 1..=10 (failures that ring); out of range → refused (exit 78) even with the feature off; a float or a string → refused as a syntax error; `scripts/setup.sh` carries `1` to `10` as is (any other spelling is not carried over) |
| `locate` | no | `"off"` | `"off"` or `"on_request"` (GitHub #679, section 2p): one position of the PC through GeoClue2 on each owner request, after a fresh passkey assertion; requires `rp_id` (exit 78 otherwise); any other string, or another type, is refused (exit 78, the value is never echoed); with `"off"` both locate routes answer `404` and no location-service connection is opened; `scripts/setup.sh` never writes it |
| `locate_funnel` | no | `false` | TOML boolean (GitHub #679, section 2p); `false`: both locate routes answer Funnel callers `403 locate_tailnet_only` (the `camera_view_funnel` rule); `true` needs `locate = "on_request"` and `allow_funnel = true` (exit 78 otherwise); any other type → refused; `scripts/setup.sh` never writes it |
| `device_bound_actions` | no | absent (policy off) | list of `"unlock"` and/or `"camera"`, each at most once (GitHub #354, section 2r): those actions accept only a device-bound credential (`BE = 0`) and answer a synced passkey `403 device_bound_required`; an unknown, repeated or differently cased entry, or another type → refused (exit 78, the value is never echoed) |
| `unlock_history` | no | `false` | TOML boolean (GitHub #921, section 2s); `true` keeps the locks and unlocks of the last 24 hours in memory and serves them to a signed-in phone; without `rp_id` it has no effect and is warned about once; any other type → refused; `scripts/setup.sh` keeps an existing `true` or `false` and never adds the key |
| `offline_alerts` | no | `false` | TOML boolean; `true` records offline intervals and sends a back-online notification (section 2j "Offline history"); requires `push_notifications = true` (exit 78 otherwise) |
| `battery_status` | no | `true` | TOML boolean; false disables every sysfs read (no battery line, `GET /api/battery` answers `disabled`, section 2g); any other type → refused |
| `[android]` | no | absent (the built-in app) | optional table at the end of the file: `package` (Android application id, at most 128 bytes) and `sha256_cert_fingerprints` (1 or 2 upper-case `AA:BB:..` SHA-256 digests); overrides the built-in app of `/.well-known/assetlinks.json` for a self-built APK; needs neither `rp_id` nor `allow_funnel` (section 2o) |
| `socket_path` | no | `$XDG_RUNTIME_DIR/soos-remote/remote.sock` | absolute, at most 107 bytes; `XDG_RUNTIME_DIR` unset or relative without `socket_path` → refused (no `/tmp` fallback) |

A missing file, an unknown key or an invalid value exits with status 78 (`EX_CONFIG`), which the
unit does not retry (`RestartPreventExitStatus=78`); runtime failures exit 1 and are restarted.
The service also refuses to start when its real or effective uid is 0.

`remote.toml` decides who is authorized and what is exposed, so it is checked like the stores
next to it (GitHub #598): it is opened without following a symbolic link, must be a regular
file owned by the service user without group/world write permission (read permission is
allowed), and its directory must be owned by the service user and not group/world-writable.
Otherwise the service exits 78 with `configuration file is a symbolic link, or it or its
directory is not owned by the service user or is group/world-writable`. `scripts/setup.sh` and
the soos desktop app write the file 0600 in a 0700 directory; a dotfile manager that links the file must
copy it instead (`chmod 0600 remote.toml`, `chmod go-w` on its directory).

The soos desktop app writes the keys that have a row in its Settings, both ways (GitHub #920.6,
`Docs/GUI_ONBOARDING_CRATE.md` section 3.1). It edits the file: comments, unknown keys and every table, `[android]`
included, stay byte for byte. A key that cannot stay on without another one goes off with it in the
same write. The new text must pass `soos-remote check-config` before it takes the place of the old one;
then the service restarts if it was running, and a change that stops it is put back, unless the change only
closed something. A restart signs the phone page out and ends a running camera view, so changes made close
together are one write. `intruder_alarm = true`, `rp_id`, `allowed_logins` and the keys without a row are
written by hand or by `scripts/setup.sh` only; setup keeps the choices of the app when it runs again.

## 6. HTTP surface

| Method + path | Response |
|---|---|
| `GET /`, `/index.html`, `/app.js`, `/scene.js`, `/style.css`, `/manifest.webmanifest`, `/icon.svg`, `/apple-touch-icon.png`, `/icon-192.png`, `/icon-512.png`, `/icon-maskable-512.png`, `/badge-96.png` | the embedded page (strict CSP `default-src 'self'`, no inline script, no CDN) |
| `GET /api/status` | `200 application/json` `{state, active, idle, idle_since_unix_s, checked_unix_ms}`; one fresh logind read |
| `GET /api/events` | `200 text/event-stream`; first event = the stream's own fresh read; then an event on every change and a keep-alive at least every 15 s; `503` beyond 4 tailnet streams or 2 Funnel streams, `403 forbidden` for a cross-site request (section 2); closed after 30 min (the browser reconnects). With the battery level on, an `event: battery` follows the first status (and alerts) event, then one on every change of the battery view (section 2g) |
| `POST /api/lock` | `202 {"result":"lock_requested"}`, `403 login_required` (no web session: Funnel, or the tailnet with `rp_id` configured; GitHub #751, as for `/api/alerts/ack`, `/api/push/subscribe`, `/api/push/unsubscribe`, `/api/push/test`, `/api/camera/stop`, `/api/ring/stop` and `/api/intruder-alarm/arm`), `403 lock_disabled` (`allow_lock = false`) / `lock_tailnet_only` (`allow_lock_funnel = false`, Funnel), `409 no_session` / `already_locked`, `429 rate_limited` (one lock per 2 s and per caller: the tailnet, or one Funnel web session), `503 unavailable`; every accepted lock logs `remote lock requested` |
| `POST /api/unlock` | JSON assertion body (section 2a). `403 unlock_disabled` (default, or the kill switch), `403 key_required` (`[hwkey] mode` requires the security key, section 2a; GitHub #817), `403 passkeys_not_configured`, `403 passkey_required` (no body), `403 passkey_rejected`, `400 bad_request`, `413 body_too_large`, `202 {"result":"unlock_requested"}`, `202 {"result":"unlock_unconfirmed"}` (`UnlockSession` was sent but its reply timed out or the flow deadline passed after it: logind may have unlocked the session, so the page keeps waiting for the status stream instead of reporting a failure; GitHub #612), `409 no_session` / `already_unlocked`, `429 rate_limited` (one unlock per 2 s, independent of the lock; or the failure lockout), `503 unavailable` / `store_unavailable` |
| `GET /api/auth/state` | `{"mode":"tailnet"\|"funnel","authenticated",…}`; an anonymous Funnel caller gets only `{"mode":"funnel","authenticated":false}`; on the tailnet also `session_required` (`rp_id` configured) and `session` (a valid web session was presented; GitHub #751). A caller with a web session, and nobody else, also gets `lock` and `locate` (`allowed`, `off` or `tailnet_only`, for the network of the request) and `camera_while_unlocked` (GitHub #921) |
| `POST /api/auth/login/options`, `POST /api/auth/login/verify` | Funnel, or the tailnet (GitHub #751; the caller's own limiter key and challenge pool): passkey login (`200 logged_in` + `Set-Cookie`), `403 passkey_rejected`, `409 no_passkey`, `429 rate_limited` / `too_many_sessions`, `503 busy` (Funnel) |
| `POST /api/auth/logout` | Funnel or tailnet: `200 logged_out`, ends the presented session and clears the cookie |
| `POST /api/auth/unlock/options` | tailnet, or Funnel with a session: an `unlock` challenge (`200 {allow_credentials, challenge, rp_id, timeout_ms}`; `allow_credentials` = every registered passkey as `{"id": <base64url>, "transports": [..]}`, store order, the stored transports or `["internal", "hybrid"]`). The login options stay `{challenge, rp_id, timeout_ms}` (no credential id) |
| `POST /api/auth/lost-mode/options` | tailnet, or Funnel with a session: a `lost-mode` challenge (`X-Soos-Action: lost-mode-options`, `Origin` required; same `200` shape as the unlock options): `403 forbidden` / `passkeys_not_configured` / `login_required`, `421 misdirected_request`. Not gated by `allow_unlock` or the kill switch |
| `POST /api/lost-mode` | `X-Soos-Action: lost-mode`, `Origin` required, JSON assertion body (section 2m): `202 {"result":"lost_mode_armed"}`, `403 forbidden` / `passkeys_not_configured` / `passkey_required` / `passkey_rejected` / `login_required`, `400 bad_request`, `413 body_too_large`, `429 rate_limited`, `503 unavailable` (daemon unreachable or refused) / `store_unavailable`. **Arms only; no route clears lost mode** |
| `POST /api/auth/locate/options` | only with `locate = "on_request"` (else `404 not_found` for every caller and method, like an unknown path); a web session is required on both paths (`403 login_required`); `X-Soos-Action: locate-options`, `Origin` required: a `Locate` challenge (same `200` shape as the unlock options), `403 forbidden` / `passkeys_not_configured`, `403 locate_tailnet_only` (Funnel without `locate_funnel = true`), `409 locate_busy`, `421 misdirected_request`, `429 rate_limited` (one start per 10 s, checked before any challenge is issued) (GitHub #679) |
| `POST /api/locate` | only with `locate = "on_request"` (else `404`); a web session on both paths; `X-Soos-Action: locate`, `Origin` required, JSON assertion body (user verification required, purpose `Locate`): `200 {"result":"located","latitude","longitude","accuracy_m","fixed_at"}` (degrees with six decimals, whole metres rounded up, Unix seconds), `400 bad_request`, `403 forbidden` / `passkeys_not_configured` / `passkey_required` / `passkey_rejected` / `login_required` / `locate_tailnet_only`, `409 locate_busy`, `413`, `421`, `429 rate_limited` (one start per 10 s, or the shared lockout), `503 locate_unavailable` / `locate_denied` / `locate_no_fix` / `store_unavailable`, `504 locate_timeout` (15 s). The position is in this answer only (section 2p); audit `remote location request outcome=…` |
| `POST /api/auth/register/options`, `POST /api/auth/register/verify` | tailnet only, with the code of `soos-remote enroll-code`; the verify body may carry the optional `transports` of `getTransports()` (at most 8 entries of 16 bytes, else `400 bad_request`; only the six WebAuthn names are stored): `200 registered`, `403 enroll_code_rejected`, `409 passkey_limit` / `already_registered` / `registration_conflict` |
| `GET /api/alerts` | tailnet, or Funnel with a session (`403 login_required` otherwise): `200` the alerts view (section 2c); `{"state":"disabled",…}` while `password_alerts` is off |
| `POST /api/alerts/ack` | no body; `X-Soos-Action: alerts-ack`, `X-Soos-Alerts-Epoch`, `X-Soos-Alerts-Through`: `200` the new view, `403 forbidden` (CSRF), `403 alerts_disabled`, `400 bad_request` (headers, or a `through` beyond the newest attempt), `429 rate_limited` (one per second), `409 stale_view`, `503 unavailable` |
| `GET /api/passkeys` | tailnet, or Funnel with a session (`403 login_required` otherwise): `200 application/json` `{"passkeys":[{number, created_unix_s, backup, fingerprint}]}` in store order (`number` is the `N` of `soos-remote passkeys remove N`, `backup` is `synced`, `sync_capable` or `device_bound`, `fingerprint` the 8-hex digest prefix of `passkeys list`); `{"passkeys":[]}` without a store, `503 store_unavailable` for an unreadable one; never a credential id, key, handle, counter or transport (GitHub #478) |
| `GET /api/battery` | tailnet, or Funnel with a session (`403 login_required` otherwise): `200 application/json` `{state, percent, charge, external_power}` (section 2g); `{"state":"disabled",…}` while `battery_status` is `false`; a reading at most 5 s old, or one bounded read |
| `GET /api/offline` | tailnet, or Funnel with a session (`403 login_required` otherwise): `200 application/json` `{state, reason, network_monitor, intervals}` (section 2j "Offline history"); `state` is `disabled`, `active` or `unavailable` (`reason` `store_failed`), `network_monitor` is `unknown`, `active` or `unavailable`, `intervals` newest first as `{reason, start_unix_ms, end_unix_ms, duration_ms}` |
| `GET /api/activity` | a web session on **both** paths (`403 login_required` otherwise), never extended by this route: `200 application/json` `{state, since_unix_ms, watching_since_unix_ms, events}` (section 2s); `state` is `disabled`, `locked`, `unlocked` or `no_session`; `events` newest first, at most 64, as `{kind, unix_ms, method}` with `kind` `locked` or `unlocked` and `method` `face`, `arrival`, `tap`, `security_key`, `usb_stick`, `phone`, `phone_internet` or `null`; each request reads the lock again; `403 passkeys_not_configured` without `rp_id`; `503 unavailable` when the reading fails or takes more than 2.5 s |
| `GET /.well-known/assetlinks.json` | public (also anonymous over Funnel), on every install: `200 application/json` with one Digital Asset Links statement (`delegate_permission/common.handle_all_urls`, the package and its certificate digests: the built-in app, or the `[android]` override), `HEAD` the same head, `405` for other methods (section 2o) |
| `GET /sw.js` | the service worker (public asset, `text/javascript`); it shows notifications and, on `pushsubscriptionchange` only, re-sends the renewed subscription once to `POST /api/push/subscribe`; on push, its only request is one `POST /api/push/receipt` for a message shown as current, and its only storage the highest sequence number seen (IndexedDB, GitHub #568) |
| `GET /api/push` | tailnet, or Funnel with a session: `{state, reason, public_key, subscriptions, devices, last_delivery, sender}`, plus `receipt` `{unix_ms, current}` once a phone confirmed a message since the start (GitHub #568); `{"state":"disabled",…}` while `push_notifications` is off |
| `POST /api/push/subscribe` | `X-Soos-Action: push-subscribe`, the browser's subscription JSON (at most 2 KiB): `200 subscribed`, `400 bad_request` / `unsupported_push_service`, `403 forbidden` / `push_disabled`, `409 too_many_subscriptions`, `413 body_too_large`, `429 rate_limited` (one per second, shared with unsubscribe), `503 unavailable` / `store_unavailable` |
| `POST /api/push/unsubscribe` | `X-Soos-Action: push-unsubscribe`, `{"endpoint":…}`: `200 unsubscribed` (also for an unknown endpoint), `400`, `403`, `429`, `503` as above |
| `POST /api/push/test` | no body; `X-Soos-Action: push-test`: `202 test_queued`, `409 no_subscriptions`, `429 rate_limited` (one per 10 s), `403`, `503` as above |
| `POST /api/push/receipt` | the service worker's delivery receipt (GitHub #568): `X-Soos-Action: push-receipt`, `{"s":<sequence number>,"r":"<receipt tag>"}` (at most 128 bytes): `200 receipt_recorded` (also for a repeated receipt), `400 bad_request`, `403 forbidden` (CSRF, or a tag that is not the one of a message issued to a stored subscription) / `push_disabled`, `403 login_required` (Funnel without a web session; never Funnel-public), `413 body_too_large` (also for a declared `Content-Length` above 128, before the body is read), `429 rate_limited` (120 requests per minute, valid or not, before the body is read; 12 valid receipts per minute and device), `503 unavailable` / `store_unavailable`; no tailnet web session needed; marks one message delivered and nothing else |
| `GET /api/camera` | tailnet, or Funnel with a session: `200 {enabled, reachable, state, max_view_s, fps, width}`; `state` is `disabled`, `idle`, `pending`, `starting` or `streaming` (no cooldown state since 2026-10-07); never a token or a frame property |
| `POST /api/auth/camera/options` | `X-Soos-Action: camera-options`, `Origin` = `https://<rp_id>`: a `CameraView` challenge (`200 {allow_credentials, challenge, rp_id, timeout_ms}`, `allow_credentials` as for the unlock options), `403 forbidden` / `camera_disabled` / `camera_tailnet_only` / `passkeys_not_configured`, `409 no_passkey`, `429 rate_limited` / `too_many_challenges`, `503 unavailable` / `store_unavailable` |
| `POST /api/camera/start` | `X-Soos-Action: camera-view`, JSON assertion body (section 2f): `200 {"result":"view_ready","stream_path":"/api/camera/stream/<token>","token_ttl_ms":10000,…}`, `403 forbidden` / `camera_disabled` (also the kill switch) / `camera_tailnet_only` / `passkeys_not_configured` / `passkey_required` / `passkey_rejected`, `400 bad_request`, `413 body_too_large`, `409 view_in_progress` / `session_unlocked` / `no_session`, `429 rate_limited`, `503 unavailable` / `store_unavailable` |
| `GET /api/camera/stream/<token>` | `X-Soos-Action: camera-stream`: `200 application/octet-stream` (`soosframe` JPEG parts until the view ends), or before the head `403 forbidden` / `camera_disabled` (also the kill switch) / `camera_tailnet_only` / `view_token_rejected` / `camera_refused`, `503 camera_unavailable` / `camera_format_unsupported`; `HEAD` → `405` |
| `POST /api/camera/stop` | no body; `X-Soos-Action: camera-stop`: `200 stopped` / `no_view`, `403 forbidden` / `camera_disabled` |
| `GET /api/ring` | tailnet, or Funnel with a session: `200 {enabled, reachable, state, remaining_s, min_volume_percent, max_volume_percent, default_volume_percent, min_duration_s, max_duration_s, default_duration_s, output}`; `state` is `idle`, `starting`, `ringing` or `stopping`; `output` is `internal_speaker`, `default_output` or `null` (unknown, or a start or stop in flight), never a device name; answers `enabled: false` while `ring` is off |
| `POST /api/auth/ring/options` | `X-Soos-Action: ring-options`, `Origin` = `https://<rp_id>`: a `Ring` challenge (same answer shape as the unlock options), `403 forbidden` / `ring_disabled` (also the kill switch), `429 rate_limited`, `503 audio_unavailable` |
| `POST /api/ring/start` | `X-Soos-Action: ring-start`, JSON body `{"volume_percent"?: 1..=100, "duration_s"?: 5..=120, "assertion": {...}}` (absent fields mean 60 and 30; unknown fields, negative, fractional, string or `null` numbers are `400 bad_request`; out of range is `400 invalid_volume` / `invalid_duration`, never clamped): `200 {"result":"ringing","volume_percent","duration_s","output"}`, `403 forbidden` / `ring_disabled` / `passkeys_not_configured` / `passkey_required` / `passkey_rejected`, `409 already_ringing` / `ring_busy` / `ring_aborted` / `no_session`, `413`, `421`, `429 rate_limited`, `503 ring_failed` / `restore_pending` / `audio_unavailable` / `unavailable` / `store_unavailable` |
| `POST /api/ring/stop` | no body; `X-Soos-Action: ring-stop`, no passkey: `200 stopped` (plus `"restored": false` when the previous volume could not be restored yet) / `not_ringing`, `403 forbidden` / `ring_disabled` |
| `GET /api/intruder-alarm` | tailnet, or Funnel with a session (never anonymous: `403 login_required`); `Sec-Fetch-Site` absent, `same-origin` or `none`, else `403 forbidden`; read-only: `200 {enabled, armed, watching, reason, state, count, threshold, remaining_s, state_file}` (section 2n); `state` is `disarmed`, `watching`, `triggered` or `ringing`; `reason` is `null` iff `watching`, else `engine_failed`, `kill_switch`, `ring_unavailable`, `alerts_unavailable`, `alerts_starting`, `lock_screen_not_monitored` or `lock_state_not_reported`; `remaining_s` only while ringing; `state_file` is `ok` or `unreadable`; with `intruder_alarm` off the fixed `enabled: false` document; never an account, a time, a source or a path (GitHub #743) |
| `POST /api/intruder-alarm/arm` | no body (a body is `413`, `400` with `Transfer-Encoding`, before routing); `X-Soos-Action: intruder-arm`, `Sec-Fetch-Site` absent or `same-origin`, `Origin` optional but `https://<host>` when present; no passkey, allowed under the kill switch: `200 armed` / `already_armed`, `403 forbidden` / `intruder_alarm_disabled`, `503 state_not_saved` / `unavailable`; audit `intruder alarm armed source=phone path=…` (GitHub #743 part 1c) |
| `POST /api/auth/intruder-alarm/disarm/options` | `X-Soos-Action: intruder-disarm-options`, `Origin` = `https://<rp_id>`: an `IntruderDisarm` challenge on the unlock limiter key (same answer shape as the unlock options), `403 forbidden` / `intruder_alarm_disabled` / `passkeys_not_configured`, `421`, `429 rate_limited` / `too_many_challenges`, `503 unavailable` / `store_unavailable`; never refused by the kill switch |
| `POST /api/auth/intruder-alarm/threshold/options` | `X-Soos-Action: intruder-threshold-options`, `Origin` = `https://<rp_id>`: an `IntruderThreshold` challenge on the unlock limiter key (GitHub #839), same refusals as the disarm options; never refused by the kill switch |
| `POST /api/intruder-alarm/threshold` | `X-Soos-Action: intruder-threshold`, `Origin` = `https://<rp_id>`, JSON body `{"threshold": 1..10, "assertion": {...}}` (both required, unknown fields refused), user verification required: `200 {"result":"threshold_set","threshold":N}` / `{"result":"threshold_unchanged","threshold":N}`, `400 threshold_out_of_range` (not counted, challenge not consumed), `400 bad_request` (counted), `403 forbidden` / `intruder_alarm_disabled` / `passkeys_not_configured` / `passkey_required` / `passkey_rejected` (counted), `413`, `421`, `429 rate_limited` (shared with unlock), `503 state_not_saved` / `unavailable` (after the assertion was used; nothing changed) / `store_unavailable`; audit `intruder alarm threshold set source=phone path=… credential=… threshold=N`, refusals `intruder alarm threshold refused path=…` (rate gated) |
| `POST /api/intruder-alarm/disarm` | `X-Soos-Action: intruder-disarm`, `Origin` = `https://<rp_id>`, JSON body `{"assertion": {...}}` (unknown fields refused), user verification required: `200 disarmed` (`{"result":"disarmed","stopped":true}` when an alarm ring was stopped, plus `"restored": false` when the previous volume is not back yet) / `already_disarmed`, `400 bad_request` (counted), `403 forbidden` / `intruder_alarm_disabled` / `passkeys_not_configured` / `passkey_required` / `passkey_rejected` (counted), `413`, `421`, `429 rate_limited` (shared with unlock), `503 state_not_saved` / `unavailable` (after the assertion was used; nothing changed) / `store_unavailable`; audit `intruder alarm disarmed source=phone path=… credential=…`, refusals `intruder alarm disarm refused path=…` (rate gated) |
| `HEAD` of a `GET` route | same headers, empty body |

`state` is one of `locked`, `unlocked`, `no_session`, `unavailable`. Any logind failure is
`unavailable`: the service never reports `unlocked` unless a fresh read returned
`LockedHint == false`. The body never contains the uid, user name, session id or seat.

Every response carries `Cache-Control: no-store` (except the font, section 2e, Letters), the CSP, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` and `Connection: close`. Requests are
bounded: 16 connections, 8 KiB head, 32 headers, 256-byte path, 5 s to send the head, 2 s per
write, no request body except on the four passkey body routes, `POST /api/camera/start`, `POST /api/ring/start`, `POST /api/lost-mode`, `POST /api/locate` and the two
push subscription routes (`413 body_not_allowed` / `400`; on those routes at most 8 KiB, `Content-Length` or strict `Transfer-Encoding: chunked`,
5 s to send it, `413 body_too_large`), 1.5 s per logind snapshot, 2 s per lock flow, 2 s per
unlock flow. A camera stream keeps its connection (one of the 16, and one of the 8 Funnel
connections over Funnel) for its whole lifetime, takes no event-stream slot, writes each part
within 2 s and has no `Content-Length` (the body ends when the connection closes).

## 7. Troubleshooting

Start with `systemctl --user status soos-remote` and `journalctl --user -u soos-remote -e`.
Logs never contain the identity, the `Host`, the effective host, a path or a header value, only
reason classes.

| Symptom | Cause | Fix |
|---|---|---|
| Unit `failed`, exit status 78, not restarted | Configuration refused: `configuration file not found`, `allowed_logins is empty`, `poll_interval_ms out of range`, `socket_path must be absolute…`, `XDG_RUNTIME_DIR is not set or not absolute`, `configuration is not valid TOML for soos-remote` (unknown key included), `soos-remote must not run as root`, or a socket directory that is a symlink, a file or not yours | Fix `remote.toml` (section 5) or the socket directory, then `systemctl --user restart soos-remote` |
| Unit `failed`, exit status 78, `configuration file is a symbolic link, or it or its directory is not owned by the service user or is group/world-writable` | `remote.toml` is a link (for example from a dotfile manager), was recreated with a permissive umask, or `~/.config/soos` is group- or world-writable (section 5, GitHub #598) | Replace the link with a copy, then `chmod 0600 ~/.config/soos/remote.toml` and `chmod go-w ~/.config/soos`; `systemctl --user restart soos-remote` |
| Unit restarts every 5 s with exit status 1 | Runtime failure: the socket directory could not be created or bound (`$XDG_RUNTIME_DIR` missing, see linger in section 4), or the poller or accept loop ended | Check the journal line before the exit; make sure `$XDG_RUNTIME_DIR` exists for your user |
| Phone gets `403` on every page | Your login is not in `allowed_logins` (compared case-insensitively, the value is the Tailscale account login, usually the e-mail), the request did not come through `tailscale serve` (no `Tailscale-User-Login`: a tagged device, a direct `curl` on the socket, or a Funnel request while `allow_funnel` is `false`), or the header was repeated | Fix the list; use a device logged in with your account; enable Funnel only as in section 2b; never expose the socket another way |
| Phone gets `421 Misdirected Request` | The effective host (`X-Forwarded-Host`, section 4) is not an allowed `*.ts.net` name / not in `allowed_hosts`, or `X-Forwarded-Proto` is missing or not `https` (`tailscale serve --http`, a port other than 443) | Use `tailscale serve --bg unix:` on port 443; set `allowed_hosts` if the name differs |
| Page shows `Unreachable` | No event for 45 s: the PC is off, asleep or off the tailnet, `tailscaled` is stopped, the unit is down, or iOS suspended the web app | Bring the page back to the foreground (it reconnects), check `tailscale status` and the unit |
| Status `Unavailable` | logind could not be read within the bounds (system bus down, `ListSessions`/`GetAll` failed or timed out, too many sessions) | `busctl --system status org.freedesktop.login1`; the status never falls back to a stale value |
| Status `No session` | None of your sessions is `Class=user`, `Remote=false` and on a seat (only SSH, a greeter, or you are logged out) | Expected from the login screen; log in locally |
| Status stays `Locked` while the desktop is open | The locker left `LockedHint = true` after an unlock: two writers of the hint race (the locker and an idle-daemon hook), a second lock surface was stacked on the first, or the old wrapper died before clearing it (GitHub #706, #517) | `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5, "`LockedHint` Stays `true` After an Unlock"; soos never writes the hint itself |
| Status stays `Unlocked` while the screen is locked | The desktop does not set `LockedHint` (sway family without the wrapper) | Section 3, first bullet |
| "Lock requested…" then "The desktop did not confirm the lock (LockedHint unchanged)" | The desktop ignores the logind `Lock` signal, or the locker runs without the `SetLockedHint` wrapper | Section 3, second bullet |
| `POST /api/lock` answers `429` | A lock was accepted less than 2 s ago | Wait and retry |
| `POST /api/lock` answers `409` | `no_session` (see above) or `already_locked` | Nothing to do if the screen is really locked. If it is not, the desktop reports a stale or forged `LockedHint` (section 8): check the wrapper of section 3 (`pkill -x`, single instance), then lock at the PC |
| `POST /api/lock` answers `403 lock_disabled` / `lock_tailnet_only` | `allow_lock = false`, or `allow_lock_funnel = false` on a Funnel request | Section 5 |
| `POST /api/unlock` answers `403 unlock_disabled` | `allow_unlock` is absent or `false` | Section 2a, if you accept its risk |
| `POST /api/unlock` answers `403 key_required` | The daemon's `[hwkey] mode` is `key_only` or `key_and_face`: the security key is required everywhere | Unlock at the PC with the key, or set the mode to `off` or `fallback` (`sudo soos-admin key-unlock <mode>`, Docs/DAEMON.md section 8c) |
| `POST /api/unlock` answers `503 unavailable` right after the passkey check, with the session locked | The daemon gave no remote unlock permit (stopped, or older than the companion) | `systemctl status soos-daemon`; update both together |
| "Unlock requested…" then "The desktop did not confirm the unlock (LockedHint unchanged)" | logind emitted `Unlock` but the locker ignored it (no `swayidle` `unlock` hook), or the wrapper did not clear `LockedHint` (an unanchored `pkill` also killed the wrapper) | Section 3; check `swayidle` runs with `unlock 'pkill -x -USR1 swaylock'` and the wrapper of `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5 |
| `GET /api/events` answers `503` | Four tailnet streams (or two Funnel streams) are already open (old suspended tabs) | Close other tabs; a stream ends by itself after 30 min. The page keeps polling the status every 15 s meanwhile, so Lock now stays usable |
| Sign-in answers `429 too_many_sessions` | Four sessions are signed in and none of the same passkey has been idle for a minute | Wait a minute and retry |
| `POST /api/unlock` answers `403 passkey_required` | The request carried no passkey assertion (an old "Unlock PC" shortcut, section 4) | Unlock from the web page (passkey check) |
| `403 passkeys_not_configured` | `rp_id` is not set | Section 2b |
| Funnel page shows the sign-in screen again / `403 login_required` | The web session expired (15 min idle, 8 h at most), was signed out, or its passkey was removed | Sign in with your passkey again |
| `409 no_passkey` | No passkey registered yet | `soos-remote enroll-code`, then register over the tailnet (section 2b) |
| `403 enroll_code_rejected` | No code, a wrong one (3 attempts delete it) or an expired one (5 min) | Run `soos-remote enroll-code` (or `soos-remote phone`) again |
| `soos-remote phone` exits `2` with `rp_id is not configured` | `remote.toml` has no `rp_id` | Set `rp_id` to the full node name (section 2b), then run it again |
| `503 store_unavailable` | The passkey store is unreadable, not `0600`, not yours, or busy | Fix the file mode/owner (`chmod 600`), check the journal |
| `503 busy` over Funnel | The Funnel capacity is in use (many simultaneous internet requests) | Retry; the tailnet path is not affected |
| `421` over Funnel only | The address used is not exactly `rp_id` (another name, a trailing dot, port 8443 or 10000) | Open `https://<rp_id>` exactly; keep Funnel on port 443 |
| The address does not resolve with the VPN off | Funnel is not active (`tailscale funnel status` empty), the `funnel` node attribute is missing, *shields up* is on, or the public DNS name is younger than about 10 minutes | Section 2b prerequisites; wait and retry |
| `tailscale funnel` refuses to start | The tailnet lacks HTTPS certificates or MagicDNS, or the node lacks the `funnel` attribute | Enable them in the admin console (section 2b) |
| Passkey prompt (Face ID, fingerprint or screen lock) never appears / `passkey_rejected` on every try | The page was not opened on `https://<rp_id>` (the passkey is bound to that exact name), the passkey was removed, or user verification was skipped | Open the exact `rp_id` address; `soos-remote passkeys list`; register again over the tailnet |
| The tab Live says "Off on this PC" | `camera_view` is absent or `false` | Section 2f |
| Camera: "The PC refused the camera view" (`403 camera_refused`) | The daemon refused the preview: `[preview] enabled`, `allowed_uids` or `remote_view` not set, or nobody is logged in at the PC's seat (SSH only, full logout) | Section 2f setup, step 2; log in at the PC |
| Camera: `503 camera_unavailable` | The daemon is stopped, the camera gives no frame, or the daemon connection failed | `systemctl status soos-daemon`; retry |
| Camera: `503 camera_format_unsupported` | A daemon older than the 2026-10-12 hardening (it forwards NV12 or MJPEG previews, which `soos-remote` does not convert), or a frame the daemon could not convert | Update and restart `soos-daemon`; check the camera with the soos desktop app |
| Camera: `403 camera_refused` while an SSH session of yours is open | An SSH session of yours, or a process left running from one (e.g. `tmux`), is open: the daemon refuses previews to processes under your user manager while your UID owns a remote session (a the soos desktop app started as a user unit is refused for the same reason) | `loginctl list-sessions` (a `remote` session of your user, possibly in state `closing`); end that process or run `loginctl terminate-session <id>` |
| `soos-push-sender.service` (user unit) `failed` with `status=226/NAMESPACE`, "Failed to set up mount namespacing" (Ubuntu 23.10 and later) | The user manager needs an unprivileged user namespace for the sandbox and AppArmor denies it (`kernel.apparmor_restrict_unprivileged_userns=1`) | The user unit is retired (GitHub #752): re-run `scripts/install_remote.sh` (it disables and removes the user unit) and `scripts/setup.sh` (it enables `soos-push-sender@<uid>.socket`), or by hand `sudo systemctl enable --now soos-push-sender@$(id -u).socket` and `systemctl --user disable --now soos-push-sender` (section 2d) |
| `soos-push-sender@<uid>.service` `failed`, exit status 78 | "sandbox not detected": a drop-in weakened the system unit's sandbox; "instance identity refused": it would run as root or as `<uid>` (`DynamicUser=` removed); "socket setup failed": started without its socket; "arguments refused": the instance is not a numeric uid | Remove the drop-in (`systemctl revert soos-push-sender@.service`), then `sudo systemctl restart soos-push-sender@<uid>.socket` (section 2d) |
| "Push sender not running on the PC" with the system service | `soos-push-sender@<uid>.socket` is not enabled, or `/run/soos-push/<uid>/push.sock` is not owned by your uid | `systemctl status soos-push-sender@$(id -u).socket`; `sudo systemctl enable --now soos-push-sender@$(id -u).socket` |
| Camera: `403 camera_tailnet_only` | Over Funnel without `camera_view_funnel = true` | Use the tailnet, or section 2f |
| Camera: `409 view_in_progress` | Another view is open (one view for the whole PC; there is no cooldown after a view) | Stop the other view, then start again |
| Face unlock falls back to the password during a view | The view and the soos desktop app hold both daemon connections of your UID (`max_connections_per_uid` = 2) and the lock screen did not send its request on the auth-reserved connection within 200 ms (a slow PAM conversation), or another process of yours holds that reserve | Close the soos desktop app during a view, or raise `max_connections_per_uid` (section 2f) |
| The page shows "Battery unknown" | The power-supply class could not be read completely within the bounds (an entry without a readable `type`, more than 64 entries or 8 batteries, a driver slower than 500 ms) | `cat /sys/class/power_supply/*/type`; a desktop without a battery shows nothing |
| Signed in in Safari but the home-screen app asks again | Safari and the home-screen app keep separate cookies | Sign in once in each |
| Android: no notification while the screen is off | A battery saver restricts Chrome (or Firefox) | Set the browser to **Unrestricted** battery usage (section 2h) |
| "Notifications could not start: the service worker did not register" | `/sw.js` could not be registered or did not activate within 10 s | Reload the page and try again; check that `/sw.js` answers `200` |
| The tailnet address does not load in one browser, but works in another or with `tailscale ping` | The browser's own secure DNS (Firefox DNS-over-HTTPS, Chrome or Edge *Use secure DNS*) bypasses MagicDNS, so the tailnet-only `*.ts.net` name does not resolve | Turn the browser's secure DNS off, or add an exception for your tailnet domain (Firefox: *Settings → Privacy & Security → DNS over HTTPS*, *Manage Exceptions*); see section 2i |
| "The PC does not accept this browser's push service (Edge on a computer, for example)…" | The browser's push service is not one of the three allowed hosts (`unsupported_push_service`; Edge desktop uses `*.notify.windows.com`) | Use Chrome, Firefox, Safari or Samsung Internet for notifications (section 2i); the refused subscription is dropped again |
| "This browser has no working push service…" | The browser refused the subscription (`AbortError` or `NotSupportedError`): Brave without *Use Google services for push messaging*, Chromium builds without Google keys | Turn the Brave setting on, or use a mandatory browser (section 2i) |
| "Notifications need a service worker, which this window does not allow…" | A private window, or a browser without service workers | Open the page in a normal window |
| "On iPhone and iPad, notifications only work in the home-screen app…" | The page is open in a Safari tab or another iOS browser | Share → **Add to Home Screen**, then open soos from the icon (iOS 16.4 or later) |
| "The browser's push service did not answer in time" / "The PC did not confirm the subscription in time" / "The PC could not be reached to save the subscription" | The subscribe or the hand-off to the PC did not finish within 10 s of the permission answer, or the PC was unreachable | Check the connection (tailnet, Funnel) and tap **Turn on notifications** again |
| Passkey buttons disabled with "This browser cannot use passkeys…" | The browser (or an in-app WebView) has no WebAuthn | Use a mandatory browser; the state of the PC stays shown on the tailnet |
| Phone gets `ERR_CONNECTION_CLOSED` over Funnel while the PC answers on the tailnet; from outside, TLS ends at once (`unexpected eof`) | The Funnel ingress has not taken the node's Funnel registration yet, although `tailscale funnel status` lists the URL and the admin console shows the Funnel badge (seen on 2026-10-23) | Re-register the node: `sudo tailscale down`, `sudo tailscale up`, then check from a network outside the tailnet (mobile data) after 1 to 2 minutes; the `serve`/`funnel` configuration is kept |
| Phone with the Tailscale app turned off still fails with `ERR_CONNECTION_CLOSED` after Funnel works | Chrome kept the tailnet (`100.x`) address of the name from when the VPN was on | In Chrome open `chrome://net-internals/#dns` → *Clear host cache* and `chrome://net-internals/#sockets` → *Flush socket pools*, or use mobile data |
| `keytool -list -v … \| grep SHA256` prints nothing (exit status 1) | `keytool` output is localised: the French one prints `SHA 256:` with a space | Run it without the filter and copy the `SHA256`/`SHA 256` line, or use `apksigner verify --print-certs app.apk` |
| `scripts/android_build.sh`: `SDK location not found` | No Android SDK or `ANDROID_HOME` unset | Install the command-line tools to `~/Android/Sdk/cmdline-tools/latest`, export `ANDROID_HOME=$HOME/Android/Sdk`, accept `sdkmanager --licenses`, then `sdkmanager "platforms;android-36" "build-tools;35.0.0" "platform-tools"` (`platforms;android-36` and `build-tools;35.0.0` are the versions of the CI job; `platform-tools` adds `adb`) |
| `scripts/setup.sh` stops at preflight: `sets <key> in a form setup cannot carry it over` | `credentials_path`, `device_bound_actions`, `allow_lock`, `allow_lock_funnel` or `camera_max_view_s` is written twice, over several lines, with an escape or with a value `soos-remote` does not accept, so a rewrite would lose it (GitHub #935) | Write the key once, in the form the message gives, then run setup again |
| `scripts/setup.sh` stops at preflight: `remote.toml was not written by setup and names no usable Tailscale login and node name` | A `remote.toml` from a manual install or an older version without exactly one valid `allowed_logins` entry and a valid `rp_id`, and options without `--tailscale-login`/`--rp-id` | Pass `--tailscale-login you@example.com --rp-id <pc>.<tailnet>.ts.net`: setup then saves your file as `~/.config/soos/remote.toml.bak-<UTC>` (mode 0600) and writes its own, keeping your explicit `false` values (GitHub #362, owner decision of 2026-10-23); `diff` the two files to re-apply a key it lists as not carried over |

## 8. Residual limitations

- **Device-bound policy** (section 2r, GitHub #354). The `BE` flag that tells a device-bound
  credential from a synced one is self-asserted by the authenticator: with attestation `none`
  nothing proves it. The policy defends against the theft of a synced passkey through its cloud
  account (that credential reports `BE = 1` and cannot unlock or start the camera view), not
  against an authenticator that lies about the flag. Enrolling one needs the allowed tailnet
  identity and the local one-time `enroll-code`, the trust anchor of every passkey, and a process
  of the owner's uid can still add a passkey of its own (section 2a). No attestation, AAGUID
  allowlist or metadata service is checked.
- **Intruder alarm** (section 2n, GitHub #743). A program running as your user can run the trusted
  locker binary and produce counted lock-screen failures (T2: a nuisance alarm at 100 % for 30 s,
  repeatable after each end, never an unlock), or delete or rewrite the state file and disarm the alarm
  silently (the trust class of `remote.toml`). A group-writable configuration directory lets group
  members delete the file; the soos desktop app refuses to write there ("Could not save the setting."). A lid
  close or a suspend never rings (T3; the count survives, and the 10-minute expiry uses monotonic
  time that excludes the suspension). With a stuck lock flag (#706) a ring may play its full 30 s
  unless it is stopped from the soos desktop app or the phone. The owner's quickshell locker sets the lock
  hint asynchronously, so a typo within about one second of locking can be missed. A disarm followed
  by a re-arm within one second is seen as "armed", so a ring in progress continues. Deleting or
  corrupting the state file disarms, audited as `intruder alarm disarmed source=file`. A phone
  disarm that times out on the engine lock or cannot save the file answers `503` after its passkey
  assertion was used (nothing changed, still armed; a retry needs a new passkey check). Any
  signed-in session can stop a ringing alarm without a passkey (D5), and the alarm stays armed. An
  arm accepted while the engine is `engine_failed` answers `armed`; the status keeps the reason.
  The state file write has no time bound, so a hung file system would stall the engine (the state
  directory is local).

- **Dedicate the Tailscale node name to the companion** (review PWEB-01, GitHub #586). The browser-side defences assume that `https://<rp_id>` serves soos-remote and nothing else: the CSRF gate trusts any same-origin script that sends `X-Soos-Action`, the service worker is registered at scope `/`, and the session cookie is a host cookie, which browsers share across ports (RFC 6265 section 8.5). Any other web content published on the same `<pc>.<tailnet>.ts.net` name (another path of port 443 through `--set-path` is the same origin; port 8443 or 10000 is another origin with the same cookie jar) can therefore act with the companion session. Serve or Funnel nothing else on this node name; give other services their own node.

  To check it, run `soos-admin remote serve-check` (GitHub #586, matrix TSV1-TSV11; setup prints it after the Serve or Funnel command). It reads `tailscale serve status --json` (foreground sessions included; Tailscale Services, which have their own DNS name, are ignored) and reports every port other than 443, every handler other than `/` on port 443, a `/` handler that is not a Unix socket, and a port 443 entry that is not plain HTTPS (a TCP forward or TLS-terminated forward such as `tailscale serve --tcp 443`, which takes port 443 away from the companion). Exit code 0 means dedicated (or nothing published), 1 means the name is shared (the findings are listed), 2 means the status could not be read or parsed (`tailscale` missing, a failure, more than 5 s, more than 256 KiB or 256 entries): a status it cannot read is never reported as dedicated. The check is read-only and advisory: it never changes the Serve configuration, it runs `/usr/bin/tailscale` by absolute path with a cleared environment, and `--format json` prints `{"verdict": "dedicated" | "not_published" | "shared" | "unknown", "findings": [...]}`. Reported paths are cut to 64 printable ASCII characters.

  Not done (ADR 2026-12-12 "Read-Only Dedicated Node Name Check for the Remote Companion"): a second per-session secret that would make the cookie alone unusable on another port (item 3 of the finding). The residual is accepted: it exists only when the owner co-hosts other content on the companion's name, which the setup guide, this section and the check all warn against.

- The user unit carries only namespace-free hardening (ADR 2026-11-20 "Unit Sandboxing and
  Core-Dump Protection", GitHub #596): `SystemCallFilter=@system-service`,
  `SystemCallErrorNumber=EPERM`, `RestrictNamespaces=yes`, `LimitCORE=0`, `MemorySwapMax=0`, on
  top of `NoNewPrivileges=yes`, `RestrictAddressFamilies=AF_UNIX AF_NETLINK`,
  `MemoryDenyWriteExecute=yes` and the other existing lines. `AF_NETLINK` is there only for the
  self-origin check of the tailnet path (GitHub #601, #898): `self_origin::system_self_addresses`
  lists the host's addresses with `getifaddrs`, which glibc implements with a `NETLINK_ROUTE`
  socket. With `AF_UNIX` alone that socket fails with `EAFNOSUPPORT`, the list is unavailable
  and every tailnet request is answered `503 unavailable` (fail closed). A netlink route socket
  reads interface and route state and cannot carry traffic off the host; the unit never allows
  `AF_INET`, `AF_INET6` or `AF_PACKET`, so the service still opens no network socket (ADR
  2026-12-22 "The `soos-remote` Unit Allows `AF_NETLINK` for the Self-Origin Enumeration"). It has no filesystem sandbox: in a per-user manager every
  `Protect*`, `Private*`, `*Paths=` or `TemporaryFileSystem=` directive implies `PrivateUsers=`,
  which stops the camera view and fails with `226/NAMESPACE` where unprivileged user namespaces
  are refused. A code-execution bug in `soos-remote` therefore still reaches the owner's home
  directory, groups and session; seccomp does not stop `connect()` to another Unix socket or
  `open()` of a file the owner can read. Even a full sandbox would leave the passkey store, the
  daemon socket and logind `UnlockSession` reachable, because the service needs them.
- A suspended iOS web app keeps its stream slot until `tailscaled` closes the proxied connection
  or the 30 min stream lifetime elapses; with four slots, the owner's own reconnects are the only
  consumer. The page shows `Unreachable` when no event arrived for 45 s (measured on the phone
  from the last event's arrival, not from `checked_unix_ms`).
- The status is only as truthful as the desktop's `LockedHint` (section 3). Any process of the
  owner's session, so anyone sitting at the unlocked desktop, can set it to `true` with one
  `busctl` call: the page then shows `Locked`, *Lock now* is disabled and `POST /api/lock`
  answers `409 already_locked` without calling `LockSession` (security review 2026-11-10,
  GitHub #613). Remote lock is no defence against someone already at the unlocked session (they
  could also stop the locker hook); the `409` guard is kept on purpose, because a second
  `Lock` signal on a locked wlroots session would start a second wrapper (GitHub #539).
- Remote lock needs no passkey assertion (ADR 2026-10-05): whoever holds a Funnel web session,
  a tailnet web session (with `rp_id` configured; GitHub #751) or, without `rp_id`, a tailnet
  login can re-lock the desktop every 2 s. Each accepted lock logs `remote lock requested`;
  `allow_lock = false` (or `allow_lock_funnel = false` for Funnel) turns it off, and
  `soos-remote passkeys remove N` drops the sessions of a passkey (GitHub #607).
- **Stolen Funnel session cookie** (review RWAN-01, GitHub #614, #749). A copied
  `__Host-soos_session` cookie reads the status (and the locks and unlocks of the last 24 hours when `unlock_history` is on,
  section 2s) and locks the PC over Funnel without a passkey
  until its session expires (15 min idle, refreshed by each request except the files of the page and `/api/activity`; 8 h absolute). Remedy:
  `soos-remote sessions revoke-all` on the PC ends every web session at its next request or
  keep-alive without removing a passkey (section 2b); sign in again on your phone afterwards. A
  cookie stolen together with a passkey needs `soos-remote passkeys remove N` as well. The
  command cannot tell which session is the stolen one, so it ends yours too; a per-session list
  (`soos-remote sessions list`: count, age, last use) is not implemented, and a process of your
  uid can also write the request file (it can only end sessions, the trust class of
  `remote.toml`).
- A stolen Funnel session cookie can acknowledge (and so remove from the page) the
  failed-password alerts without a passkey (security review 2026-11-10, GitHub #563, kept as a
  residual: the acknowledgement deletes the entries by owner decision of 2026-10-06). Push
  notifications already delivered and the system journal keep the attempts.
- Remote unlock does not apply the presence account guard (`pam_faillock` tally, account or
  password expiry, locked password): the service runs as the owner and cannot read them. An
  administrator who locks an account should end its sessions; `/etc/soos/disabled` stops
  remote unlock at once (section 2a; GitHub #637).
- The locked-session rule of the camera view is enforced by `soos-remote` only; the daemon
  serves any active local seat session of the owner (GitHub #595, follow-up).
- Identity headers are trusted because `tailscaled` strips client copies (verified on Tailscale
  1.102.4): a downgrade of `tailscaled` below 1.102.4, or a future release that stops stripping
  them, re-opens the forged-header risk, and the service cannot detect the proxy version.
- The host and transport checks rely on `tailscale serve` setting `X-Forwarded-Host` and
  `X-Forwarded-Proto` (verified with Tailscale 1.102.4, 2026-10-06; section 4); a Serve
  release that stops sending them makes every proxied request `421` (fail-closed, section 7),
  never `200`.
- Funnel classification relies on `tailscaled` setting `Tailscale-Funnel-Request: ?1` (verified
  in the Tailscale 1.102.4 source, undocumented): a release that stops sending it makes Funnel
  requests `403` (fail-closed), never authenticated.
- Over Funnel an anonymous `POST /api/auth/login/options` answers `409 no_passkey` when no
  passkey is registered, so an internet client can learn whether one exists (no credential id,
  user handle or identity is disclosed; candid review MINOR finding, follow-up).
- An allowed tailnet identity or a signed-in Funnel session learns the registered credential
  ids through the unlock and camera options (`allow_credentials`, ADR 2026-10-12); a credential
  id is an opaque public identifier that cannot sign, and an anonymous client never sees one.
  When the passkey sits in a third-party provider and several providers are enabled, Android may
  still show a picker at unlock (section 2h); sign-in keeps the picker by design.
- A device-bound (non-synced) passkey presenting the same counter twice concurrently is accepted
  twice (clone detection only, never an authentication bypass; synced iCloud Keychain and Google Password Manager passkeys report
  `0/0` and are unaffected; candid review MINOR finding, follow-up).
- Failed-password alerts (section 2c): a process running as the owner can create false
  lock-screen alerts, relabel the class of a helper-only attempt, and, while it keeps forging
  untrusted owner-side `pam_unix` failures, hide the lock-screen attempts that only `unix_chkpwd`
  logs; only `_UID=0` lines cannot be forged without root (lines trusted through `_EXE`, such as
  `sudo`, `su` or a configured locker, can be forged through journald's PID-reuse race: false
  alerts and relabelling only, never the suppression of a trusted failure). A helper-only check
  can carry the class of another recent attempt of the same side and account (the count stays
  right). The service needs a group that reads the whole system journal. With volatile journal
  storage the history does not survive a reboot. An attempt whose journal line or user-name
  field exceeds the bounds (24 KiB line, 4 KiB field) is skipped; this can only concern accounts
  other than yours. The kernel pipe buffer and `serde_json`'s escape scratch buffer are not
  wiped. A `journalctl` stalled for more than 2 s inside the 24 h replay, or silent for 2 s right
  after a cold start, can report `active` before the replay ends (later lines still count). A
  lock screen outside `lock_screen_programs` is not monitored; the page says so only when none
  of the configured paths (or the files they currently resolve to) exists. Lock-screen trust is
  a string comparison of journald's kernel-resolved `_EXE` with the list; soos never runs a
  lock-screen program, so the gap between a re-resolution and the comparison (at most about
  12 s) can only mis-trust lines for one interval, never execute anything (#743). A process
  running as you that can re-point a configured symlink you own can place up to 3 binaries of
  its choice in the trusted list of that entry (the same false-alert class as above: a nuisance
  alert, never an unlock); on NixOS the root-owned `/etc/soos/lock-screen/<name>` path closes
  this. An old target stays trusted until it is removed or evicted by 3 newer ones. Each
  re-resolution runs a few `stat` calls on the service's single thread: a configured entry on a
  hung network file system can stall the service for the duration of one `stat` (the path is
  your own configuration). On NixOS the `sudo` and `su` sources stay partly unseen, because the
  setuid paths the reader matches (`/usr/bin/su`, `unix_chkpwd`) are FHS paths; the lock-screen
  source is not affected. Any local account can
  forge `su` lines naming you or root through the same race (false alerts and false
  notifications, sharing the 20-per-hour notification budget, so a genuine summary can arrive
  up to an hour late with its counts intact) and can still make the reader lag with such lines
  (the page then shows "catching up", and notifications arrive late, never lost). An `su`
  replaced while running (`_EXE` ending in ` (deleted)`) is not matched by the journal query of
  another account. Without linger nothing is monitored or pushed while you are logged out. `journalctl` inside the exact unit sandbox is verified on the
  owner's hardware (matrix row RMC59).
- Push notifications (section 2d): a detailed notification is readable on the locked phone
  (iPhone: use *Show Previews: When Unlocked*; or `push_previews = "generic"`); vendor battery
  savers on Android may delay pushes (section 2h); a renewed subscription is lost until the next
  app open when the PC refuses the worker's single request (section 2h); Apple (or Google,
  Mozilla) sees delivery metadata (time, the fixed size, an opaque per-install `Topic` per
  message kind that does not name the kind, urgency, TTL, the VAPID `sub` and key, the PC's address), never the content (GitHub #602); an owner-uid process can cause false
  notifications (at most 20 per hour) and can use the sender socket to post to the three push
  hosts; a compromised sender can reach abstract-namespace sockets (for example Xwayland's
  `@/tmp/.X11-unix/X0`) and forge replies; a client of your uid that delays `soos-remote`
  beyond 18 s can cause a duplicate notification; a newer summary replaces a pending
  `Retry-After` retry and is sent at once;
  any signed-in caller (an allowed tailnet identity or a Funnel session) can register a device
  (check the device list); a stolen Funnel session can acknowledge failed-password alerts, but
  acknowledged entries stay in the thread of Activity for 24 hours, marked "Seen" (section 2c, #563),
  so it cannot hide them from the page; a renewal without the old subscription (some browsers) or above the
  2048-byte limit leaves the stale device until a 404/410 or `push remove`; the sender still
  reads world-readable files outside its hidden paths (`/etc`, `/usr`) and the `/proc` entries of
  your other processes, and its start-up check does not detect a bind added under `/run`; `ring`, `rustls` and the RustCrypto crates are not independently audited.
- Live camera view (section 2f):
  - Any process of your UID can already read frames through the GUI preview
    (`allowed_uids`), start a unit named `soos-remote.service`, or run `soos-remote` outside
    its unit (then classified as a local client, bypassing `remote_view`): `remote_view` is an
    administrative opt-in and an audit aid, not a boundary.
  - Whoever can pass the user verification (Face ID, fingerprint or screen lock) on a device
    holding your passkey (iCloud Keychain or Google Password Manager compromise included) can watch the camera; a stolen Funnel cookie alone gives no view, but can call
    `POST /api/camera/stop` (harmless); it can no longer lock the owner's limiter nor fill the
    owner's unlock or camera-view challenge room (per-session keys and pools, section 2b,
    GitHub #614).
  - A view holds one of your UID's 2 daemon connections and up to 10 of the 40 preview requests
    per second shared with the soos desktop app: with the soos desktop app open as well, a lock-screen face request
    uses the single auth-reserved connection; a process of your UID can occupy that reserve for
    up to 200 ms per connection (password fallback for a face request in that window). At each
    proactive reconnect (at
    most every 25 s) the client waits at most 200 ms for the daemon to release the old
    connection; a PAM request in that window can still be refused at admission (password
    fallback).
  - Pixels transit `tailscaled` (and, over Funnel, Tailscale's relays, TLS terminated on the
    PC); kernel socket buffers and `tailscaled`'s memory are outside soos' control; the phone
    can screen-record.
  - The on-screen indicator covers the swaylock-plugin widget and hyprlock only (GitHub #763,
    section 2f "Awareness"); the GNOME Shell extension and an unlocked session show nothing
    yet, and the camera LED does not reveal a view while presence scans keep the camera on
    (GitHub #591); the `camera view started` / `ended` journal lines name the path and passkey.
  - The daemon reads the peer cgroup by PID after `SO_PEERCRED`; PID reuse within a connection
    is theoretically possible and only affects this administrative classification.
- Battery level (section 2g): the value is only as fine as the kernel and the firmware report
  it, and reaches the page up to about 5 s late; `external_power` is unknown without a readable
  `online` attribute; a single battery without a readable `capacity` shows "Battery level
  unknown" even if it exposes an energy pair (fail closed, never recomputed). At service stop
  the runtime waits at most `RUNTIME_SHUTDOWN_TIMEOUT_MS` (1 s) for blocking tasks: a battery
  read stuck in a hung driver is abandoned, and the same bound applies to every other blocking
  task still running then (a push store write, which is temp file + `fsync` + `rename` and so
  never leaves a torn store).
- Browser support (section 2i): capability flags are hints for the page only (every server check is the
  same for every browser); feature detection cannot see a push service that is present but broken until
  `subscribe` answers (bounded by 10 s); a browser without `EventSource` polls the status every 15 s, which
  refreshes a Funnel web session's idle timer while the page is open (as an open stream does) and shows no
  battery line; engines without container queries get an approximate box for the turned camera picture (clipped when the
  stage is capped by `max-height: 70vh`; in full screen the box ignores the safe-area padding and `100vh` is the
  large viewport on mobile); pre-Baseline engines (Firefox ESR 115 included) are best effort; there is no
  automated cross-engine run yet (hardware rows RXB12–RXB20).
- Offline history (section 2j "Offline history"): the notification comes after the fact; a PC kept offline is never
  reported in real time (tiers 2 and 3). An outage shorter than 30 s, or one that starts and ends
  between two 5 s readings, is not recorded. Wall times are as good as the PC's clock. After a
  crash or a power loss, a `shutdown_or_crash` interval starts at the last heartbeat (up to 60 s
  early). A nightly shutdown gives one `shutdown_or_crash` notification each morning. A laptop that
  sleeps often fills the 32 rows with `sleep` rows. A notification not yet sent when the service
  stops is lost (the interval stays in the history). A wired PC with the Wi-Fi radio off reports
  an unplugged cable as `wifi_disabled`. A process of your UID can edit `remote-network.json`
  (forged history, bounded to 32 rows and 8 KiB; false notifications bounded by the shared budget
  of 20 per hour). The service reads 4 bus properties every 5 s (about 69 000 calls a day) and
  writes the heartbeat at most once a minute.
- The `bind` → `chmod 0600` window of the socket is closed by the `0700` parent directory and
  the unit's `UMask=0077`; the service must therefore be started through the unit (or with the
  same umask).
- Android app (section 2o; ADR 2026-12-11): a Trusted Web Activity with no credential code; the
  first Gradle verification metadata is trusted on first use; the Digital Asset Links check needs
  the public Funnel host, so a tailnet-only PC opens in a Custom Tab with an address bar; after a
  confirmed pairing, another `*.ts.net` site could copy the public statement. The release APK is
  not debuggable (GitHub #498); one release key signs every install, held only in the owner's
  offline backup and the secrets of the environment `release` from which CI signs, and losing it
  means users reinstall (`Docs/RELEASING.md` section 2.7). The built-in fingerprint names the owner's release
  key since 2026-12-22 (GitHub #735); an APK signed by any other key opens with an address bar. The owner's
  local rebuild matches CI's SHA-256 only with the same JDK and build tools.
- PC unreachable alerts of the Android app (section 2o): the heartbeat is best effort. Doze and
  App Standby defer its checks, so an alert can come well after 30 minutes; a force stop
  cancels it until the app is opened again; Battery Saver, Data Saver or the restricted battery
  setting can block its background network, and a phone network that does not reach the
  tailnet can raise a false "PC unreachable".

- Passkeys and their visibility (security review 2026-11-10, #478):
  - **Sharing the soos passkey** gives unlock and camera access. A synced passkey (iCloud
    Keychain, Google Password Manager, a password manager) is the same credential on every
    device of the account: whoever can pass the user verification on any of them (a second
    device left with someone, an Apple "shared passwords and passkeys" group, a shared vault of
    a password manager) can sign in over Funnel, unlock the PC and watch the camera, and the
    server cannot tell the copies apart. Do not share it; the `credential` fingerprint of the
    audit lines and the activity notices of section 2d make such use visible, not impossible.
  - **soos never shows a QR code** to sign in, unlock or open the camera. The only QR code is
    the pairing code that `soos-remote phone` prints in your own terminal, or that the desktop
    app shows after a click on **Show the code**; it opens the soos address itself to register
    a passkey over the tailnet. A cross-device sign-in (the "use a phone" QR code
    of a browser on another computer, then Bluetooth proximity) lets that other computer ask
    your phone to approve a soos prompt on the real soos address: approving it there hands
    that screen the sign-in, the unlock or the camera view. The page names the action before
    every passkey prompt ("Sign in to soos", "Unlock the PC", "Start the camera view", "Add
    this device's passkey"); the phone's own prompt names only the site. Never approve a soos
    prompt for a QR code shown on another screen.
  - **Passkey changes are reported.** The service keeps the set of stored passkeys (SHA-256
    digests of the credential ids only) in `remote-passkeys-seen.json` next to the passkey
    store (`0600`, at most 1 KiB). Any change, a direct edit of `remote-passkeys.json` by a
    process of your uid included, gives one `warn` line `passkey set changed added=N
    removed=M` and an activity notice (section 2d), at the next request that reads the store
    (any Funnel request, the web app's passkey list) or at the next service start. A missing
    record (first start, upgrade) is created silently; an unreadable one counts every passkey
    as added. The record is a file of your uid like the store: code running as you can rewrite
    both and stay silent (the structural fix, a dedicated service uid, is a follow-up of
    #585). The web app lists every passkey (number, fingerprint, sync state, date) from
    `GET /api/passkeys`.
  - **After any compromise of your account** (malware, an unlocked desk, a lost device):
    `soos-remote passkeys list` and `soos-remote passkeys remove N` for every passkey you do not
    recognise (a planted entry can carry any date), `soos-remote push list` /
    `soos-remote push reset` (the push key and the device list are files of your uid too),
    then a password change. Code that ran as you can also have left a passkey that outlives it
    and a password change; `scripts/install_remote.sh --uninstall` keeps the stores.
  - A Funnel **login** and a **camera view** send no notice; only the audit lines record them
    (owner questions of #478). The store records no last use of a passkey.

## 9. Out of scope (each needs its own ADR)

- An automatic re-lock after a remote unlock (owner decision D-F). The crate still never names
  `SetLockedHint`, the `Unlock` signal or a session-ending method (invariant RMC-S3).
- Funnel on ports 8443 or 10000, other attestation formats than `none`, other algorithms than
  ES256, several users.
- A hosted identity provider or any OAuth/OIDC/SAML login ("Sign in with Proton", SimpleLogin,
  Google, Apple), mTLS or client certificates, native-app Credential Manager passkeys, a device
  key in the Android app and Android Key Attestation (GitHub #354 Parts 2 and 3; ADR 2026-12-18
  "Device-Bound Phone Authentication for `soos-remote`").
- Any other public exposure path (Cloudflare Tunnel, Cloudflare Access, a custom domain, a
  reverse proxy): explored separately; it needs its own ADR before it may reach this socket.
- **Lock-state notifications** and tailnet unlock notifications (an unlock over Funnel is
  notified since #478, section 2d "Activity notices"), Funnel login notifications, camera view notifications (removed 2026-10-07),
  real-time "monitoring lost" notifications (section 2j "Offline history" covers only the after-the-fact back-online
  notification, and section 2o the opt-in PC unreachable alerts of the Android app; the watchdog needs its own
  ADR), a "network changed"
  notification, notification actions, and push hosts other than Apple,
  Google and Mozilla (section 2d covers failed-password alerts and the test notification, section
  2j "Offline history" the back-online notification).
- Any recording, snapshot or still image of the **live camera** view (section 2f), audio capture and camera audio,
  H.264/WebRTC or any other live camera transport, an on-screen indicator outside the lock-screen
  adapters of `Docs/LOCKSCREEN_WIDGET.md` §2.1 (GitHub #763 follow-ups), any image decoder
  inside `soos-remote` (the daemon converts frames for it), and any embedding or evidence access.
- Any phone-chosen sound, text-to-speech or remote volume control: the ring (section 2m) plays one
  embedded alarm only; audio capture of any kind stays out of scope.
- Continuous tracking, location history, geofencing, a position in a notification, a map loaded by the
  phone (a map drawn from data that the PC downloads is part 3 of GitHub #921, with its own ADR), locating a PC that is offline, suspended or off, and any location source
  that needs a paid API key on the PC (section 2p is one fix per owner request only; GitHub #679).
- Battery time-to-empty or time-to-full, battery health or cycle count, peripheral batteries
  (`scope=Device`), low-battery notifications, any write to sysfs, UPower.
- Any native Android app feature beyond its heartbeat (section 2o: the app is the web app; ADR 2026-12-11), FCM direct API keys, Edge desktop push (`*.notify.windows.com`; the page says so,
  section 2i), Android Shortcuts/Tasker integration (pointer in section 2h only).
- System-wide packaging (`install.sh`, deb/rpm/Arch): deferred until the owner approves the
  merge; `scripts/install_remote.sh` is the only installer.
