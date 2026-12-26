# Security Policy

soos is a PAM module, a root daemon and a phone companion that can unlock a desktop session. A
flaw in it can let someone into a computer, so please report vulnerabilities privately.

## Reporting a vulnerability

- Use GitHub private vulnerability reporting:
  <https://github.com/soos-security/soos/security/advisories/new> (repository **Security** tab,
  **Report a vulnerability**). Only the maintainers see the report.
- **Do not open a public issue**, pull request or discussion with the details. If the private
  form is not available, open a public issue that says only that you need a private security
  contact, with no technical detail (use the bug form and write "private contact" in its required
  fields), and wait for a maintainer to answer.
- Include what you can: the affected component (`pam_soos.so`, `soos-daemon`, `soos-remote`,
  `soos-push-sender`, the installer, a PAM recipe in the documentation, ...), the commit or
  release, the distribution and desktop, the configuration that matters (for example
  `remote.toml` with secrets removed), the steps to reproduce and the impact you expect.
- Never send passwords, passkeys, session cookies, face images, templates or keys. A
  description of where they appear is enough.

## Scope

In scope: authentication bypass or fallback to `PAM_SUCCESS` on an error, liveness (presentation
attack) bypasses beyond the documented limits, privilege escalation through the daemon or the
installer, leaks of frames, templates, keys or passwords, anything that lets a remote client of
`soos-remote` unlock, lock, watch the camera or register a passkey without the owner's passkey,
and documentation that tells an owner to run a command that weakens their host.

Documented limits are not new vulnerabilities, but reports that show a documented limit is worse
than described are welcome: see the README "Security model" section, `AI/ARCHITECTURE.md` §2 and
`Docs/REMOTE_COMPANION.md` §8.

## Supported versions

soos has no stable release line yet. Fixes land on `main`; install from the latest `main` (or the
latest tagged release once releases exist). Older commits receive no backported fixes.

## Disclosure

- We acknowledge a private report as soon as we can, assess it, and develop the fix privately.
- The report, the fix and any public issue describing the vulnerability are published once the
  fix is merged, and credit is given unless you prefer otherwise.
- Please keep the details private until then. If no fix is available after 90 days, we agree with
  you on a publication date.
