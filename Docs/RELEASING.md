# Releasing soos

Status: **no release has been published.** This page describes the release dry run that exists
today (ADR 2026-10-18 "Release Dry Run Publishes Nothing"), the release flow decided for the first
release (ADR 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag
Workflow", GitHub #716, slice 2 of epic #361) and the steps only the owner can do.

## 1. Release Dry Run (available now, publishes nothing)

`scripts/release_dry_run.sh` builds the release source files locally from the committed `HEAD`:

| File | Content |
|---|---|
| `soos-<version>.tar.gz` | `git archive` of `HEAD` under `soos-<version>/`, every mtime = the commit time, `gzip -n -9` |
| `soos-<version>-vendor.tar.zst` | `soos-<version>/vendor/` (`cargo vendor --locked`) and `soos-<version>/.cargo/config.toml` (vendored sources), sorted names, owner `0/0`, mtime = the commit time, `zstd -12` |
| `SHA256SUMS` | SHA-256 of both tarballs |

`<version>` is the `version` of `[workspace.package]` in `HEAD:Cargo.toml`; `SOURCE_DATE_EPOCH`
is `git log -1 --format=%ct HEAD`. Two runs on the same commit give byte-identical files.

```bash
scripts/release_dry_run.sh --dry-run          # print the plan, write nothing
scripts/release_dry_run.sh                    # fetch, vendor, build into target/release-dry-run/
scripts/release_dry_run.sh --offline          # same, without the fetch step (crates already cached)
scripts/release_dry_run.sh --out-dir DIR      # another output directory
scripts/release_dry_run.sh --check-vendor VENDOR_DIR CARGO_LOCK   # only the vendor check
```

- Only committed content is packed; uncommitted changes print a warning and are left out.
- The only network access is `cargo fetch --locked`; `cargo vendor` runs `--offline`.
- After vendoring, every `.cargo-checksum.json` package checksum is compared with `Cargo.lock`
  (same set, crates.io only); any difference fails the run.
- Exit codes: `0` success, `1` failure, `2` usage error.

Building from the two tarballs (what a distribution build farm does, without network):

```bash
tar -xzf soos-<version>.tar.gz
tar --zstd -xf soos-<version>-vendor.tar.zst
cd soos-<version>
ORT_SKIP_DOWNLOAD=1 cargo build --locked --offline --release --workspace --no-default-features --features system-onnxruntime
```

The build needs the distribution ONNX Runtime with its pkg-config file and Rust ≥ the declared
`rust-version` ([PACKAGING_AND_PROVISIONING.md](PACKAGING_AND_PROVISIONING.md) §7.5). Set
`RUSTUP_TOOLCHAIN` (or use the distribution `rustc`) when the pinned `rust-toolchain.toml`
toolchain is not installed.

CI runs `tests/docker/release_dry_run_test.sh` inside the `system-onnxruntime` job, which runs on
push to `main` and on manual dispatch only (GitHub #789) and is required on `main`; to check a
branch before merging, dispatch it with `gh workflow run ci.yml --ref <branch>`. Two runs must be
byte-identical, then the tarballs alone build the release workspace in the clean Arch image under
`--network none`, with no `.git` and no cargo registry. Nothing is uploaded: the repository is public, so the dry run never creates a GitHub
Actions artifact, a tag or a release ([CI_CD_AND_SECURITY.md](CI_CD_AND_SECURITY.md)).

## 2. Release Flow (ADR 2026-12-09, GitHub #716)

The first public version is `0.1.0` (owner ruling of 2026-12-09); `1.0.0` comes only by a later
owner decision after the physical validation of #296. Delivery: PR 1 (this page and the ADR), PR 2
(`scripts/release_notes.sh`, `CHANGELOG.md`), PR 3 (`.github/workflows/release.yml`,
`packaging/release_signers`). Until PR 2 and PR 3 are merged, the steps that use them are planned,
not available.

### 2.1 Versioning

Semantic Versioning 2.0.0. The tag `v<version>` always equals `[workspace.package] version` of the
tagged commit. The next version follows from the Conventional Commit squash subjects on `main` since
the previous tag:

| Change since the previous tag | While `0.x` | From `1.0.0` |
|---|---|---|
| Breaking change (`!` after the type, or a `BREAKING CHANGE` footer) | minor | major |
| `feat` | minor | minor |
| Anything else (`fix`, `perf`, `docs`, `chore`, `ci`, ...) | patch | patch |

Only a release pull request changes the version.

### 2.2 Changelog

`CHANGELOG.md` at the repository root has one section per version, newest first:
`## [<version>] - <YYYY-MM-DD>` with the groups "Breaking changes", "Features", "Fixes" and "Other
changes" (empty groups are left out). `scripts/release_notes.sh` builds a section from the
first-parent squash subjects of `main` (git only, no network, the same bytes for the same range),
turns the ` (#NNN)` suffix into a pull request link and suggests the next version:

```bash
scripts/release_notes.sh --suggest v0.1.0 main                       # next version only
scripts/release_notes.sh v0.1.0 main                                 # section, suggested version, date of main
scripts/release_notes.sh --version 0.2.0 --date 2026-12-20 v0.1.0 main
scripts/release_notes.sh --date Unreleased ROOT main                 # first release, not tagged yet
```

`FROM-REF` is the previous release tag, or `ROOT` for the first release (the whole history). Six early
commits of `main` have non-English subjects; `scripts/release_notes_subjects.tsv` maps their full SHA
to the English subject used instead (English-only policy), and a malformed line is an error. Exit
codes: `0` success, `1` unknown ref, empty range or bad value, `2` usage error. Only the newest
section may be dated `Unreleased`; the release pull request regenerates it with its date. An
invariant keeps the newest `CHANGELOG.md` version equal to `[workspace.package] version`, `pkgver`
of the PKGBUILD and `Version:` of the RPM spec (`release_notes_contract`, RLW3–RLW4).

### 2.3 Release pull request

Branch `chore/release-v<version>`, title `chore(release): v<version>`. It sets
`[workspace.package] version` (and the matching `Cargo.lock` entries), `pkgver` of
`packaging/arch/PKGBUILD` and `Version:` of `packaging/rpm/soos.spec` (the #210 invariant checks
both), and adds the generated `CHANGELOG.md` section (it replaces an `Unreleased` section of the
same version). It goes through the normal gate and squash merge. For the first release the version
is already `0.1.0`: the release pull request only regenerates the `## [0.1.0] - Unreleased` section
with `scripts/release_notes.sh --date <YYYY-MM-DD> ROOT main`.

The same pull request adds the release to the `soos-gui` AppStream metainfo
(`packaging/desktop/io.github.soos_security.soos.metainfo.xml`), newest first, with the version
and date of the dated `CHANGELOG.md` section: `<releases><release version="<version>"
date="<YYYY-MM-DD>"/></releases>`. An invariant fails while the newest dated section is missing
from it (`desktop_metadata_contract`, DSK5; GitHub #361).

### 2.4 Release signing key (SSH, not OpenPGP)

The owner creates one ed25519 SSH key used only for releases, kept offline, never in the repository,
in CI secrets or in an agent environment:

```bash
ssh-keygen -t ed25519-sk -C soos-release -f ~/.ssh/soos_release   # on a FIDO2 security key
ssh-keygen -t ed25519    -C soos-release -f ~/.ssh/soos_release   # otherwise, with a passphrase
```

Its public key goes into `packaging/release_signers` (OpenSSH `allowed_signers` format) by its own
pull request, and its fingerprint (`ssh-keygen -lf ~/.ssh/soos_release.pub`) into `README.md`:

```text
soos-release namespaces="git,file" ssh-ed25519 AAAA...
```

OpenPGP is not used for soos releases. Channels that require it for their own uploads (Launchpad
PPA, Debian) use the uploader's key, decided with stage 1 of #361. Rotation or revocation is a pull
request on `packaging/release_signers` plus a `README.md` note.

### 2.5 Tag workflow

`.github/workflows/release.yml` runs only on a pushed `v*` tag, with `contents: read` except in its
last two jobs:

1. **verify**: checks out `main` and runs the gate from there, never from the tagged commit it
   judges. The tag must still point at the commit that started the run. Then
   `scripts/release_verify_tag.sh --main-ref origin/main <tag>` accepts the tag only when its name
   is `v<MAJOR.MINOR.PATCH>`, it is an annotated tag, the tagged commit is an ancestor of
   `origin/main`, the tip of `origin/main` carries `packaging/release_signers` with at least one
   signer (the current list: a signer removed on `main` can no longer sign), `git verify-tag`
   accepts the SSH signature against it, `[workspace.package] version` equals the tag version, and
   the newest `CHANGELOG.md` section is that version with a date (not `Unreleased`). It prints the
   version and nothing else. While no signer is registered, every tag is refused (fail closed).
   Run it locally before pushing a tag: `scripts/release_verify_tag.sh --main-ref origin/main v<version>`.
   The tag and `main` are fetched anonymously: this assumes a public repository.
2. **build**: checks out the verified commit by SHA (never the tag name again, so a tag moved after
   verification is not built) and runs `scripts/release_dry_run.sh`; its `SHA256SUMS` is passed on as
   a job output (text, not an artifact).
3. **draft**: allowed to write contents, in the environment `release`. It checks out
   the same commit, runs the dry run again, stops unless its `SHA256SUMS` is byte-identical to the
   build job's, then creates a **draft** GitHub Release for the existing tag
   (`gh release create --draft --verify-tag`) with both tarballs, `SHA256SUMS` and the newest
   `CHANGELOG.md` section as notes. The token is given to that one step only.
4. **android-apk** (`Release: signed Android APK`, owner decision of 2026-12-13 on GitHub #735):
   the only other job allowed to write contents, also in the environment `release`, and only on
   the owner's repository. It builds the release APK of the verified commit like
   `.github/workflows/android.yml`, signs it with the Android release key of four environment
   secrets, checks the signer against the built-in fingerprint and attaches `soos-android.apk`
   and `soos-android.apk.sha256` to the draft (section 2.7). Without the secrets it attaches
   nothing and the rest of the release is unaffected.

No job signs `SHA256SUMS`, publishes a non-draft release, pushes or uploads an Actions artifact;
only the android-apk job reads a secret (the Android signing key, never the SSH release key).
Pull requests and pushes to `main` never run it.

Limit: GitHub runs the workflow file of the tagged commit, so whoever can push a `v*` tag can also
rewrite these jobs, including removing `environment: release` from the draft job. So
the tag ruleset is the control that matters: only the owner may create `v*` tags (section 3), and
branch protection keeps `main`, where the gate and the signers live, reviewed. The required reviewer on the environment
`release` adds a confirmation for an unmodified run started by mistake; it is not a defence against a
modified workflow. The draft job also re-fetches the tag and stops if the tag object changed since
verification.

### 2.6 Steps for one release

| # | Step | Who |
|---|---|---|
| 1 | Open the release pull request (section 2.3) and merge it when CI is green | Agent or owner |
| 2 | `git switch main && git pull`, then the signed tag: `git -c gpg.format=ssh -c user.signingkey=~/.ssh/soos_release.pub tag -s v<version> -m "soos <version>"` and `git push origin v<version>` | Owner-only |
| 3 | Wait for the draft GitHub Release created by the tag workflow | CI |
| 4 | `scripts/release_dry_run.sh` on the tagged commit, on the owner's machine; its `SHA256SUMS` must equal the draft's, or the release stops | Owner-only |
| 5 | `ssh-keygen -Y sign -f ~/.ssh/soos_release -n file SHA256SUMS`, then upload `SHA256SUMS.sig` to the draft | Owner-only |
| 6 | Approve the `android-apk` job in the environment `release` and check that the draft carries `soos-android.apk` and `soos-android.apk.sha256` (section 2.7); without the signing secrets, sign and attach it by hand (section 2.7, manual fallback) | CI, approved by the owner |
| 7 | Publish the draft | Owner-only |

Anyone can verify a release:

```bash
git -c gpg.ssh.allowedSignersFile=packaging/release_signers verify-tag v<version>
ssh-keygen -Y verify -f packaging/release_signers -I soos-release -n file -s SHA256SUMS.sig < SHA256SUMS
sha256sum -c SHA256SUMS
```

### 2.7 Android app APK (signed by CI)

The Android app (`Docs/REMOTE_COMPANION.md` section 2o) is published with each release as
`soos-android.apk`, so that
`https://github.com/soos-security/soos/releases/latest/download/soos-android.apk`, the download
link of the companion page, always serves it. Users never need a JDK, the Android SDK or
`keytool`: they download the signed APK.

**What CI does (owner decision of 2026-12-13 on GitHub #735).** `.github/workflows/android.yml`
builds the unsigned release APK twice on every `v*` tag and checks that both builds have the same
SHA-256. The job `Release: signed Android APK` (`android-apk`) of `.github/workflows/release.yml`
then runs after the draft exists, on the owner's repository only, in the environment `release`:

1. It checks that the four signing secrets are set. If one is missing, it writes a notice, skips
   every other step and attaches no APK: never an unsigned or debug one. The rest of the release
   is unaffected.
2. It reads the pinned fingerprint with `scripts/android_release_fingerprint.sh` (the
   `BUILT_IN_ANDROID_CERT_FINGERPRINT` of `crates/remote/src/lib.rs`, as 64 hex digits) and
   fails, before any build, if the constant is ever the all-zero placeholder (it pins the
   owner's release key since 2026-12-22).
3. It builds the APK of the verified commit exactly like `android.yml` (Temurin 17.0.16+8,
   `platforms;android-36`, `build-tools;35.0.0`, `scripts/android_build.sh ci`, then
   `scripts/android_build.sh release <sha256>` from clean, same SHA-256).
4. It decodes the keystore into `$RUNNER_TEMP` with mode 0600, signs with `apksigner sign` (the
   passwords reach `apksigner` through its environment, never its command line), removes the
   keystore, and checks with `apksigner verify --print-certs` that the APK has exactly one signer
   whose certificate SHA-256 is the pinned fingerprint. Any mismatch fails the job and nothing is
   attached. An `always()` step removes the keystore even when a step fails.
5. It checks that the tag object is the verified one, then attaches `soos-android.apk` and
   `soos-android.apk.sha256` to the draft.

The key and its passwords are never committed and never printed. Signing is not reproducible
(ECDSA), but the APK it signs is: anyone can rebuild the unsigned APK and compare.

**One-time owner steps.** The signing key is the trust anchor of every Android install. It is
dedicated to the app, never in the repository, and lives only in the owner's backup and in the
secrets of the environment `release` (readable only by jobs that deploy to it: `v*` tags, with
the owner's approval).

1. **The key.** Reuse the existing release key if you have one: its certificate is the one the
   built-in fingerprint must name. Otherwise create it once (any JDK has `keytool`):
   `keytool -genkeypair -keystore ~/soos-android.jks -alias soos -keyalg EC -groupname secp256r1 -validity 10000`.
2. **Check the fingerprint.** Compare the `SHA256:` line of
   `keytool -list -v -keystore ~/soos-android.jks -alias soos` (without colons, lower case) with
   the output of `scripts/android_release_fingerprint.sh`. If they differ, or the script reports
   the placeholder, either reuse the key whose fingerprint is built in, or set the constant to
   your key's fingerprint in a separate pull request, merged before the release tag. CI never
   changes the constant, and it refuses to attach an APK signed by any other key.
3. **The four secrets**, in the environment `release` (create it first, section 3, item 3):

   ```bash
   base64 -w0 ~/soos-android.jks | gh secret set SOOS_ANDROID_KEYSTORE_B64 --env release
   gh secret set SOOS_ANDROID_KEYSTORE_PASSWORD --env release   # prompts; nothing in the shell history
   gh secret set SOOS_ANDROID_KEY_ALIAS --env release --body soos
   gh secret set SOOS_ANDROID_KEY_PASSWORD --env release        # prompts
   ```

4. **A backup.** Keep an offline backup of `~/soos-android.jks` and its two passwords (for
   example an encrypted USB key and a password manager), then remove the local copy if you wish.
   GitHub never shows a secret again. Keep it safe: losing it, or changing it, means a new fingerprint:
   installed apps open with an address bar until the PCs run the release with the new constant,
   and users reinstall the app signed with the new key (Android refuses an update signed with
   another key).

After that, each release needs no Android step from the owner beyond approving the job in the
environment `release` and checking that the draft carries both files before publishing it. A
release published without `soos-android.apk` breaks the download link, which follows the newest
published release.

**Manual fallback** (no secrets set, or CI cannot sign): before the draft is published,

1. Read the SHA-256 of the unsigned APK in the summary of the `Android (release build)` run of
   the tag.
2. Rebuild it on the tagged commit with the same toolchain as CI (Temurin 17.0.16+8,
   `platforms;android-36`, `build-tools;35.0.0`): `scripts/android_build.sh release <sha256>`
   fails unless your build has that SHA-256. On NixOS use
   `nix develop .#android -c scripts/android_build.sh release <sha256>` (`Docs/NIXOS.md`
   section 7); if its JDK or `aapt2` gives other bytes, build on a host with the CI toolchain
   instead. Never sign an APK whose hash differs.
3. Sign and check it (`apksigner` is in the SDK build tools):
   `apksigner sign --ks ~/soos-android.jks --ks-key-alias soos --out soos-android.apk android/app/build/outputs/apk/release/app-release-unsigned.apk`,
   then `apksigner verify --print-certs soos-android.apk`: the certificate SHA-256 must equal
   the output of `scripts/android_release_fingerprint.sh`.
4. Attach `soos-android.apk` and `sha256sum soos-android.apk > soos-android.apk.sha256` to the
   draft release under exactly those names.

**The fingerprint.** `BUILT_IN_ANDROID_CERT_FINGERPRINT` is the SHA-256 of the release key's
certificate, the default of the `[android]` table: every PC serves it in its Digital Asset Links
statement, so Chrome opens the released app full screen. It stays fixed from release to release.
Since the owner decision of 2026-12-22 (GitHub #735) it pins the owner's dedicated release key
(`~/soos-android.jks`, alias `soos`, EC P-256): `apksigner verify --print-certs` on the signed APK
prints the certificate SHA-256
`c6f055c6fb07ae6c043d19ea5396d5e7a3898b4a59a32b1cc2226ee254e80f1d`, which is the output of
`scripts/android_release_fingerprint.sh`. Before that it was an all-zero placeholder, and the
script still refuses one.

## 3. Owner-only Checklist

These steps need the owner's key, account or decision. No script or CI job in this repository
performs them.

| # | Step | Owner-only because | Status |
|---|---|---|---|
| 1 | Create the SSH release key (section 2.4), commit its public key to `packaging/release_signers` and publish its fingerprint in `README.md` | The key is the root of trust of every release | Owner-only, pending |
| 2 | Choose the first version | Product decision | Done: `0.1.0` (owner ruling of 2026-12-09) |
| 3 | Restrict `v*` tags to the owner with a repository ruleset (the control that matters, section 2.5). Create the environment `release` before the first tag (GitHub would otherwise create it without protection), add the owner as required reviewer, leave "Prevent self-review" off (single owner) and limit its deployments to `v*` tags | Repository settings | Owner-only, pending |
| 4 | Steps 2, 4, 5, 6 and 7 of section 2.6 for each release: signed tag, local `SHA256SUMS` check, signature, the signed Android APK, publishing the GitHub Release | Needs the keys and the final decision | Owner-only, pending |
| 5 | Point `packaging/arch/PKGBUILD` `source=()` (empty today) and the `Source0` of `packaging/rpm/soos.spec` at the published tarball URLs, with their checksums | Needs a published URL | Owner-only, pending |
| 6 | Submit to channels: AUR, Fedora COPR, Ubuntu PPA, openSUSE OBS (then official repositories) | Accounts and maintainer identity (`soos-security`, maintainer email) | Owner-only, pending |
| 7 | Decide the soos-models package (#361 Q3), the package split (Q5) and the app id / desktop file / AppStream metadata (Q2) | Product decisions | Owner-only, pending |
| 8 | Create or reuse the dedicated Android signing key (section 2.7, never in the repository), set its certificate SHA-256 as `BUILT_IN_ANDROID_CERT_FINGERPRINT` in `crates/remote/src/lib.rs` by its own pull request if it differs (an owner decision of GitHub #735), store it as the four `SOOS_ANDROID_*` secrets of the environment `release` and keep an offline backup | The key is the trust anchor of every Android install | Key created and fingerprint pinned (owner decision of 2026-12-22, GitHub #735); the four secrets and the offline backup: owner-only, pending |

Never: a release from an unsigned tag, a signing key in the repository, the SSH release key in
CI secrets, a non-draft release created by CI, tarballs uploaded as Actions artifacts, a release
whose `SHA256SUMS` differs from a local dry run of the same commit, or an Android APK signed
outside the `android-apk` job and the manual fallback of section 2.7, by a debug key, by a key
whose certificate is not the built-in fingerprint, or whose unsigned SHA-256 differs from CI's.
