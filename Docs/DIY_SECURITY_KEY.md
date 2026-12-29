# Build Your Own FIDO2 Security Key (Raspberry Pi Pico 2 and pico-fido)

This guide builds a FIDO2 security key from a Raspberry Pi Pico 2 (RP2350) and the open-source
**pico-fido** firmware, hardens it, and uses it with soos: enrol it with `soos-admin key enroll`,
unlock with its PIN and a press of its button, and optionally lock the session when it is
unplugged. The same key also works as a passkey for websites and for OpenSSH `sk-` keys.
GitHub #818. The soos side is described in [Hardware Key Adapter Crate](HWKEY_ADAPTER_CRATE.md),
[Hardware Key Crate](HWKEY_CRATE.md), [Daemon Reference](DAEMON.md) (`[hwkey]`) and
[PAM Module Specification](PAM_MODULE.md) (`key_pin`).

No firmware binary is shipped in this repository. You download it from upstream, at the pinned
version below, and check its checksum.

> **Read this first.**
> - A home-made key resists a normal thief, not an equipped laboratory: see
>   [§8 Honest limits](#8-honest-limits).
> - Secure boot and secure lock burn one-time-programmable (OTP) fuses. They cannot be undone,
>   and a wrong step can make the board unusable.
> - The soos physical key feature is still being finished (GitHub #817): the setup step that
>   gives the daemon access to FIDO devices is not written yet, so this guide adds it by hand
>   ([§6.1](#61-give-the-daemon-access-to-fido-devices)). The end-to-end check of soos with a
>   real Pico 2 key is also still open ([§10](#10-what-this-guide-could-not-verify)).

---

## 1. What you build

| Part | What it does |
|---|---|
| Raspberry Pi Pico 2 (RP2350) | The microcontroller that holds the key. "Available now from $5" on the [Raspberry Pi product page](https://www.raspberrypi.com/products/raspberry-pi-pico-2/). |
| pico-fido v8.0 | The firmware. It turns the board into a USB FIDO2 (CTAP 2.x) and U2F authenticator over the standard HID driver, so no extra driver is needed. AGPL-3.0. [Repository](https://github.com/polhenarejos/pico-fido). |
| The BOOTSEL button | The "touch" (user presence) button. See [§2](#2-hardware). |
| A FIDO2 PIN | User verification. The key locks itself after too many wrong PINs. |

What soos needs from a key, and what pico-fido v8.0 offers (checked in its source at the tag
`v8.0`, file `src/fido/cbor_get_info.c`):

| soos requirement (`soos-admin key enroll`) | pico-fido v8.0 |
|---|---|
| CTAP 2.1 with `credProtect` | announces `FIDO_2_0` to `FIDO_2_3` and the `credProtect` extension |
| A PIN, PIN/UV auth protocol 2 (the PIN blind relay of soos needs protocol 2; a key with protocol 1 only can be enrolled, but never unlocks and only serves lock on removal) | announces PIN protocols 1 and 2; 8 PIN retries by default (`MAX_PIN_RETRIES` in `src/fido/fido.h`) |
| ES256 (P-256) | SECP256R1 supported |
| A signature counter (soos clone detection) | one device counter, incremented on use |

---

## 2. Hardware

- **A Raspberry Pi Pico 2, with the RP2350.** Do **not** use the original Pico (RP2040). The
  pico-fido README says the RP2040 "lacks this level of security hardware": data in its flash,
  private and master keys included, "can be easily accessed or dumped", so a stolen RP2040 key
  may expose its keys
  ([README, Security Considerations](https://github.com/polhenarejos/pico-fido/blob/v8.0/README.md#security-considerations)).
  The RP2350 can keep a master key in OTP memory behind secure boot ([§4](#4-hardening)).
- **A data USB cable** (micro-USB on the Pico 2).
- **A case.** Any 3D-printed Pico case works if it leaves the **BOOTSEL button** reachable,
  for example with a printed plunger: it is the touch button.
- **About an extra button:** on a Pico board the firmware reads the BOOTSEL button as the
  presence button (`picok_get_bootsel_button` in `src/button.c` of
  [pico-keys-sdk](https://github.com/polhenarejos/pico-keys-sdk/blob/7c5f4d9b95d5c17531a45c74c673822242d4d376/src/button.c),
  the SDK commit pinned by pico-fido v8.0). A separate button wired to a GPIO pin is **not**
  read by this firmware. A bigger button only works wired in parallel with BOOTSEL, which means
  soldering on the board; this guide does not cover it.

---

## 3. Flash pico-fido (pinned: v8.0)

Pinned release: **pico-fido v8.0**, published 2026-08-23,
<https://github.com/polhenarejos/pico-fido/releases/tag/v8.0> (tag object
`32b2b7162e0a5429540d11fcb10ee8bcdb586bc4`). The Pico 2 file is `pico_fido_pico2-8.0.uf2`.

| File | Size (bytes) | SHA-256 |
|---|---|---|
| `pico_fido_pico2-8.0.uf2` | 893440 | `97116184551ad3c7510225e3e114f4e36ff09f50bce1f4e79a72a5c7f778c168` |

The SHA-256 is the digest GitHub shows for this release asset; a download on 2026-12-17 matched
it. Do not take the `pico_fido_pico-8.0.uf2` file: it is for the RP2040 Pico.

```sh
curl -LO https://github.com/polhenarejos/pico-fido/releases/download/v8.0/pico_fido_pico2-8.0.uf2
echo "97116184551ad3c7510225e3e114f4e36ff09f50bce1f4e79a72a5c7f778c168  pico_fido_pico2-8.0.uf2" \
  | sha256sum --check
```

Stop if the check does not print `OK`.

Flash it (steps of the [pico-fido README](https://github.com/polhenarejos/pico-fido/blob/v8.0/README.md#build-for-raspberry-pico)):

1. Hold the `BOOTSEL` button while you plug the Pico 2 in.
2. Copy `pico_fido_pico2-8.0.uf2` to the USB mass-storage drive that appears.
3. The drive disconnects and the board restarts with the firmware.
4. A blinking LED means the device is ready.

Check that Linux sees a FIDO authenticator. With libfido2's tools
([`fido2-token` manual](https://developers.yubico.com/libfido2/Manuals/fido2-token.html)):

```sh
fido2-token -L
```

The release files use the USB VID:PID `2E8A:10FE`, granted by Raspberry Pi (README, Download).

You can also build the firmware yourself (README, "Build for Raspberry Pico"); see
[§4.1](#41-the-presence-button) for the one build option that matters here, and the secure boot
consequence in [§4.3](#43-secure-boot-and-secure-lock-irreversible).

---

## 4. Hardening

Do these steps **before** you enrol the key anywhere.

### 4.1 The presence button

In pico-fido v8.0 the presence button is **off until the device is commissioned**: when no
presence timeout is configured, the firmware reports the user as present without waiting for a
press (`button_wait` in `src/button.c` of pico-keys-sdk: "Disabled by default ... unless it is
commissioned"). soos requires a touch (the UP flag) for enrolment and unlock, but a key that sets
the flag without a press gives no touch protection. Turn the button on in one of two ways:

- **PicoKey App** (upstream's desktop application): *Configuration* → *Presence button timeout
  (s)*, then *Commission device*
  ([upstream docs](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/picokeyapp/configuration.md)).
  Its source code is not published, and upstream says the board must be **registered** in the
  app before commissioning, which needs a license
  ([license and registration](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/picokeyapp/license.md)).
  This guide could not check the price or terms of that license.
- **Your own build** with the CMake option `FORCE_BUTTON_WAIT` (`CMakeLists.txt` at `v8.0`): the
  firmware then always waits for the press, 30 s when no timeout is configured. A build of your
  own is not signed by upstream, so it cannot use upstream's secure boot
  ([§4.3](#43-secure-boot-and-secure-lock-irreversible)).

Check it: during [§6.3](#63-enrol-the-key) the LED must signal "press to confirm" (almost always
on, off for 100 ms every second, README "Led blink") and the enrolment must wait for your press.
If it finishes without a press, the button is not on.

### 4.2 Set a FIDO2 PIN

soos refuses a key without a PIN ("the key has no PIN set: set one first"). Set one with
libfido2 (the manual: "Sets the PIN of device. The user will be prompted for the PIN"):

```sh
fido2-token -L                     # find the /dev/hidrawN of the key
sudo fido2-token -S /dev/hidrawN   # set the PIN (4 to 63 characters for soos)
```

Use a PIN you do not use anywhere else, longer than 4 digits. After 8 wrong PINs in a row the
key blocks (pico-fido default); soos never relays a PIN to a key with fewer than 3 retries left,
so a wrong PIN typed at soos can never block the key by itself ([Daemon Reference](DAEMON.md),
`[hwkey] mode`).

### 4.3 Secure boot and secure lock (irreversible)

What the firmware does with the RP2350's OTP memory (pico-keys-sdk `src/otp/otp_rp2350.c` at
the pinned commit, and upstream's
[OTP fuses page](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/production/otp-fuses.md)):

- **OTP encryption of the stored keys is automatic.** At first start on an RP2350, the firmware
  writes a random 32-byte master key encryption key (MKEK) to OTP row `0xE90`, writes its
  complement next to it as "chaff", and locks OTP page 58 so that non-secure code and the USB
  bootloader cannot read it (`0x3C` in the page lock: secure read-write, non-secure and
  bootloader inaccessible). The MKEK encrypts the keys and seeds kept in flash.
- **Without secure boot this is not enough.** Anyone holding the key can hold BOOTSEL, flash
  their own firmware, and that firmware runs as secure code, which may read page 58. The README:
  the MKEK is "inaccessible from outside secure code" when "Secure Boot is enabled, and
  optionally, Secure Lock".
- **Secure boot** writes a fixed boot key hash (upstream's signing key, the same value as
  `config/rp2350/secure_boot.json`) to OTP and sets `CRIT1.SECURE_BOOT_ENABLE`. From then on the
  boot ROM only starts firmware signed with **upstream's** key: you can no longer flash your own
  build or any unsigned firmware on this board.
- **Secure lock** also marks every other boot key invalid, sets `CRIT1.DEBUG_DISABLE` and the
  glitch detector, and makes OTP pages 1 and 2 read-only for the bootloader. Upstream: "Secure
  Lock is irreversible. Enabling it incorrectly may permanently brick the device"
  ([security initialization](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/picokeyapp/security.md)).

How to turn them on: PicoKey App, *Security* → *Secure Boot* and *Secure Lock* → *Enable
Security Options*, again only on a registered board (same page). pico-fido v8.0 ships no open
tool for this step (the open `pico-fido-tool.py` was removed after v6.4).

Before you burn anything, follow upstream's conservative rule
([OTP fuses](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/production/otp-fuses.md#conservative-operating-rule)):
confirm the chip (RP2350), confirm the exact firmware build and tool, test on a board you can
lose, and record the state before and after. Flash and check the firmware first, burn last.

If you do not enable secure boot, say so to yourself honestly: the key then protects against
someone who only plugs it in, not against someone who reflashes it.

---

## 5. Check the key before soos

1. `fido2-token -L` lists it.
2. Register it on a WebAuthn test page in a browser: the browser asks the PIN, the LED asks for
   a press, the registration waits for it.
3. Optionally reset it once on a test board and set it up again, so you know the recovery path
   (upstream [quick start](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/picofido/quickstart.md), step 6). A reset erases every credential on
   the key, the soos one included.

---

## 6. Use it with soos

Everything below runs as root on the soos host and uses only the commands and settings of
[Hardware Key Adapter Crate](HWKEY_ADAPTER_CRATE.md), [Daemon Reference](DAEMON.md) `[hwkey]` and
[PAM Module Specification](PAM_MODULE.md) "Security key PIN".

### 6.1 Give the daemon access to FIDO devices

`soos-daemon.service` keeps `DevicePolicy=closed`. Until the setup step of GitHub #817 writes it
for you, every key mode refuses (password fallback) and the removal lock never arms unless you
add the hidraw drop-in yourself:

```sh
sudo systemctl edit soos-daemon
```

```ini
[Service]
DeviceAllow=char-hidraw rw
```

`soos-admin key enroll` does not need it: it runs in your root shell, not in the daemon unit.

### 6.2 Choose a mode

Edit `/etc/soos/daemon.toml` (the full rules are in [Daemon Reference](DAEMON.md), `[hwkey]`):

```toml
[hwkey]
# off (default), key_only, key_and_face or fallback
mode = "fallback"
# lock the session when the verified key is unplugged (default false)
lock_on_removal = true
```

| Mode | Unlocks with |
|---|---|
| `off` | the face only, as without the feature |
| `key_only` | the key with its PIN and a press; the face is not used |
| `key_and_face` | a matched face **and** the key |
| `fallback` | the face; the key only when the camera is unavailable, never after a face that did not match |

A key mode needs more time for the key search and the press: raise `connection_timeout_ms` in
`daemon.toml` to `5000` (`soos-admin status` flags a shorter value on its "Security Key Unlock"
line), then restart the daemon: `sudo systemctl restart soos-daemon`.

### 6.3 Enrol the key

Plug in only this key (or name it with `--device hidrawN`), then:

```sh
sudo soos-admin key enroll --user <account> --label pico2
```

It needs a terminal, asks the key's PIN without echo, then asks for the press (BOOTSEL). It
prints the key id, the user and the label; nothing is stored on any failure. Check it:

```sh
sudo soos-admin key list
```

### 6.4 Let PAM ask the PIN

The PIN reaches the key through the blind relay of `pam_soos.so`, and the module asks it only on
a stack whose `pam_soos.so` line has the bare `key_pin` argument, with `timeout_ms` raised so
the press fits:

```pam
auth [success=done default=ignore] pam_soos.so key_pin timeout_ms=5000
```

Add `key_pin` only where the application shows every PAM prompt to you: `sudo`, `login`, `su`,
a greeter with a real conversation. **Never** on `swaylock` or `swaylock-plugin`: they answer
every hidden prompt with the password you typed, which would reach the key as its PIN and spend
its retries. For `sudo`, `su`, `doas` and polkit, the daemon also needs `[auth] elevation = "allow"`:
with the default `"deny"` it refuses those services before it tries the key, and you get the
password prompt (read the trade-off in [Daemon Reference](DAEMON.md) `[auth]` first). See
[PAM Module Specification](PAM_MODULE.md) and
[Distribution Deployment Guide](DISTRIBUTION_DEPLOYMENT.md) for the per-distribution stacks.

At the prompt: type the key's PIN at `Security key PIN: `, press BOOTSEL when you see
`[soos] Touch the security key now.`, and `[soos] Security key verified. Unlocking...` follows.
A wrong PIN ends in `[soos] Security key not accepted.` and the normal password prompt.

### 6.5 Lock on removal

With `lock_on_removal = true` and the hidraw drop-in, the daemon checks a newly plugged enrolled
key with a silent assertion (no press, no PIN). Once it is verified, unplugging it locks every
seat session that is not locked yet. It never unlocks. An unlock by key does not by itself arm
the removal lock (a known limit of ADR 2026-12-12 "Physical Security Key PIN Blind Relay and
Unlock Modes", item (8)).

### 6.6 A lost or stolen key

```sh
sudo soos-admin key list            # find its key id
sudo soos-admin key revoke <key-id> # revoked for ever, stays listed
sudo soos-admin key purge           # optional: drop revoked keys from the store
```

Also remove it from every website and from `~/.ssh/authorized_keys` on every server
([§7](#7-other-uses-websites-and-ssh)).

---

## 7. Other uses: websites and SSH

- **Websites**: the key is a standard WebAuthn authenticator, usable as a passkey or as a second
  factor wherever the site accepts security keys.
- **SSH** (OpenSSH 8.2 or later, [release notes](https://www.openssh.org/txt/release-8.2);
  `verify-required` needs 8.4, [release notes](https://www.openssh.org/txt/release-8.4)):

  ```sh
  ssh-keygen -t ed25519-sk -O verify-required -f ~/.ssh/id_ed25519_sk
  ```

  Use `-t ecdsa-sk` if the client or the server refuses `ed25519-sk`. The private file is only a
  handle: it is useless without the key. Upstream's
  [SSH page](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/picofido/ssh.md)
  covers resident keys and the other options.

---

## 8. Honest limits

What the key resists, when it is set up as above (button on, PIN set, secure boot and secure
lock on an RP2350):

- **A normal thief.** The private keys cannot be read over USB, the flash is encrypted with a key
  kept in OTP, and the key blocks after 8 wrong PINs. soos also needs the press and refuses to
  relay a PIN below 3 retries left.

What it does **not** resist:

- **An equipped attacker.** A microcontroller is not a secure element. Upstream's own
  [threat model](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/security/threat-model.md)
  puts decapping, microprobing, advanced fault injection, power and electromagnetic side
  channels and laboratory extraction **out of scope**, and says: "For threats involving a
  well-funded laboratory, use certified secure hardware."
- **The RP2350 security was broken in Raspberry Pi's 2025 hacking challenge.** Raspberry Pi
  announced on 2025-01-14 that it received "not one but four valid submissions" that extracted
  the OTP secret
  ([results](https://www.raspberrypi.com/news/security-through-transparency-rp2350-hacking-challenge-results-are-in/)):
  a voltage glitch on `USB_OTP_VDD` (erratum E16, no mitigation), a supply-voltage glitch in the
  USB bootloader reboot API (E20), laser fault injection on the secure boot check (E24, no
  mitigation), and focused ion beam / passive voltage contrast reading of the antifuse OTP
  (IOActive, "(almost) demonstrated"). Hextree also reported an electromagnetic double fault
  that bypasses the OTP lock through PICOBOOT (E21), and that the glitch detectors miss many
  glitches even at their highest sensitivity. The mitigations Raspberry Pi names for E20 and E21
  are `BOOT_FLAGS0` OTP flags; the fuses upstream lists as burned by pico-fido do not include
  them ([OTP fuses](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/production/otp-fuses.md#summary)).
  Someone who keeps your key for a while and owns such equipment can extract its secrets and
  clone it.
- **A key without secure boot** can be reflashed by anyone holding it ([§4.3](#43-secure-boot-and-secure-lock-irreversible)).
- **A compromised computer** can ask the key to sign while it is plugged in; the press confirms
  presence, not what is signed (threat model, "Host attacker").

A commercial key with a certified secure element (a YubiKey, for example) is stronger against
the equipped attacker. Choose it when that attacker is in your threat model.

**Keep a backup key.** Enrol a second key (home-made or bought) for the same account
(`soos-admin key enroll` accepts up to 8 active keys per user), keep it somewhere else, and keep
your account password: every soos refusal falls back to it. When a key is lost, revoke it at
once ([§6.6](#66-a-lost-or-stolen-key)).

---

## 9. Sources

| Fact | Source |
|---|---|
| Features, RP2040 warning, flashing, VID:PID, LED states | [pico-fido README at v8.0](https://github.com/polhenarejos/pico-fido/blob/v8.0/README.md) |
| Release, file names, SHA-256 digests | [pico-fido v8.0 release](https://github.com/polhenarejos/pico-fido/releases/tag/v8.0) |
| CTAP versions, PIN protocols, `credProtect` | `src/fido/cbor_get_info.c` at `v8.0` |
| 8 PIN retries | `src/fido/fido.h` at `v8.0` |
| `FORCE_BUTTON_WAIT` | `CMakeLists.txt` at `v8.0` |
| BOOTSEL as presence button, button off until commissioned | [pico-keys-sdk `src/button.c`](https://github.com/polhenarejos/pico-keys-sdk/blob/7c5f4d9b95d5c17531a45c74c673822242d4d376/src/button.c) |
| MKEK in OTP, page lock, secure boot, secure lock | [pico-keys-sdk `src/otp/otp_rp2350.c`](https://github.com/polhenarejos/pico-keys-sdk/blob/7c5f4d9b95d5c17531a45c74c673822242d4d376/src/otp/otp_rp2350.c), [OTP fuses](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/production/otp-fuses.md) |
| OTP page lock field encoding | [pico-sdk `otp_data.h`](https://github.com/raspberrypi/pico-sdk/blob/master/src/rp2350/hardware_regs/include/hardware/regs/otp_data.h) (`PAGEn_LOCK1`: `LOCK_S` bits 1:0, `LOCK_NS` 3:2, `LOCK_BL` 5:4, value 3 inaccessible) |
| PicoKey App configuration, security, registration | [picokeys-docs](https://github.com/polhenarejos/picokeys-docs/tree/3124cc32453adee9860b78306a2146fc16a42e7c/docs/picokeyapp), [PicoKey App repository](https://github.com/polhenarejos/picokeyapp) ("The source code of the application is not published") |
| Threat model | [picokeys-docs threat model](https://github.com/polhenarejos/picokeys-docs/blob/3124cc32453adee9860b78306a2146fc16a42e7c/docs/security/threat-model.md) |
| RP2350 hacking challenge results | [Raspberry Pi, 2025-01-14](https://www.raspberrypi.com/news/security-through-transparency-rp2350-hacking-challenge-results-are-in/) |
| Pico 2 price | [Raspberry Pi Pico 2 product page](https://www.raspberrypi.com/products/raspberry-pi-pico-2/) |
| `fido2-token` | [libfido2 manual](https://developers.yubico.com/libfido2/Manuals/fido2-token.html) |
| OpenSSH `sk-` keys | [OpenSSH 8.2](https://www.openssh.org/txt/release-8.2), [8.4](https://www.openssh.org/txt/release-8.4) |

---

## 10. What this guide could not verify

- **No real-hardware test yet.** Registering a Pico 2 key with soos, unlocking with it, and a
  wrong PIN being refused have not been run on real hardware; that check belongs to the owner
  and to the hardware step of GitHub #817 (PR 5). The soos side is covered by the software key
  tests of [Hardware Key Adapter Crate](HWKEY_ADAPTER_CRATE.md).
- **That the v8.0 release files are signed for upstream's secure boot key.** Upstream's build
  script passes a signing key (`SECURE_BOOT_PKEY` in `build_pico_fido.sh`) and PicoKey App offers
  secure boot for its firmware, but this guide did not inspect the signature inside the UF2.
- **The PicoKey App license**: price, terms, and whether secure boot or commissioning can be
  done without it.
- **Wiring an external button** in parallel with BOOTSEL on the Pico 2.
- **Secure boot with your own signing key** on a self-built firmware (the Raspberry Pi
  `picotool` route) is not covered.
