# 510: The lock-screen eyes show a refusal only for a face that was seen

GitHub #1049, matrix LEB7.

## Why

The daemon ends every scan without an unlock as `not_recognized`, also when nobody is there. On the PC of the owner the
camera was switched off by its key: Linux still streams from it, so a scan failed about every 4 seconds and the eyes
turned amber each time.

## What changed

- `core/moods.mjs`: with the face-in-view signal of #840, the look of a refusal needs a face seen during that scan. A
  daemon without the signal behaves as before, because the reason is unknown.
- `core/palette.mjs`: a refusal is red instead of amber (owner, 2026-12-28), for a face and for a wrong password. The bar
  of the soos design needs a lighter red than a black one, and a light bar a darker one.
- `LockEyesFeed.qml`: the face changes after the state, so that the end of a scan is judged with the face of that scan.
- The colours of the reference render, used by the `eyes` design of the other lockers, do not change.

## Tests

`tests/lock-eyes/fixed_bar.test.mjs`, five new `LEB7` tests. No existing test was changed.
