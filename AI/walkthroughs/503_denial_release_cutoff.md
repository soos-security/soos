# 503: A face denial never waits for a late inference

## What changed

- `crates/daemon/src/consensus.rs`: a PAM (`Interactive`) run waits for its inference with
  `tokio::time::timeout`, bounded by what is left of the request deadline. On expiry the run is finalized with
  the captures already evaluated. A presence (`Background`) run waits as before.
- `crates/daemon/src/dispatcher.rs`: such a run is always answered `Deny` / `ScoreBelowThreshold`, what a
  non-root peer gets for a spoof veto. The abandoned capture also sets the face-in-view bit of the lock screen,
  as a spoof veto does.
- `crates/daemon/tests/it/denial_release_cutoff_tests.rs`: contracts DRC1 to DRC8.
- ADR 2026-12-26 "A Face Denial Never Waits for a Late Inference", `Docs/DAEMON.md` §4,
  `Docs/POLICY_CRATE.md` §4.2.

No existing test and no tolerance changed.

## Why

A denial must take the same time whatever its reason (VPAD-01, GitHub #631). The hold releases every denial
at the request deadline, but it cannot shorten a decision that comes after it. A non-match evaluates captures
until the deadline and then waited for the last one, however slow. A spoof veto is decided at the first
capture and was almost never late. Walkthrough 495 left this residual open.

## Tests

An inference is stalled for 3 s against a decision budget of 1 s. Before the change DRC1, DRC2, DRC3 and DRC5
failed, and DRC4 (presence unchanged) passed. After it the five pass. The expected estimate of DRC3 was
corrected once while writing it: one sample is clamped to 1000 ms and weighs 1/4, so it gives 250 ms.

The first candid review found that the cut-off alone moved the leak from the timing to the verdict. The
embedding runs only after PAD passed, so a client that tunes its deadline could have a live first capture
abandoned (`Unavailable`) and a spoof evaluated in time (`Deny`). DRC6 and DRC7 failed on that version and pass
with the dispatcher rule. The second review found the same difference in the face-in-view bit (`LockStateFace`,
GitHub #840), set by a spoof and not by an abandoned capture: DRC8 failed, then passed once both set it.

## Measurements

Throwaway program, not committed: `release-fast`, real SCRFD, MiniFASNet and SFace on a mock camera (640x480,
30 fps), forced face and live/spoof result, real `ConnectionDispatcher` over a socket, 1000 ms client budget.
Runs before and after the change alternate. "Loaded" is 16 busy loops on 16 threads. Builds of other sessions
ran during parts of both series, so "not loaded" is not an idle PC.

| Answer after the floor | n | > 5 ms before | > 5 ms after | max before | max after |
|---|---|---|---|---|---|
| non-match, not loaded | 250 | 6 | 0 | 30.6 ms | 2.9 ms |
| non-match, loaded | 250 | 8 | 0 | 27.6 ms | 3.7 ms |
| spoof veto, not loaded | 100 | 0 | 0 | 5.0 ms | 2.5 ms |
| spoof veto, loaded | 100 | 2 | 0 | 6.0 ms | 3.9 ms |

Five of the six late non-matches of the "not loaded" row come from one block of 50 requests during which another
build started; the four other blocks had 1 in 200.

An owner who matches got `Allow` in time (within the 50 ms PAM still waits after the floor) in 250 of 250
requests before and after when not loaded. When loaded:

- before, 248 of 250: one `Allow` came 57 ms after the floor, too late for PAM, and one request ran out of time;
- after, 249 of 250: the one refusal is a cut-off. Its third inference had run for 353 ms (estimate 269 ms) at the
  floor; whether it would have ended within the 50 ms is not known.

These runs predate the dispatcher rule for abandoned inferences, which changes the verdict and the reason, not
the timing.

## Limits

- Measured on one PC, with a mock camera and outside the service's cgroup.
- An unlock whose last capture ends in the 50 ms after the floor is now refused, and a spoof seen only by the
  abandoned capture does not arm the back-off (ADR item (4)).
- An empty room whose inference is cut off also sets the face-in-view bit (ADR item (4)).
- How long the inference slot stays busy and the latency estimate still depend on earlier inferences, as before
  this change (ADR item (6)).
- The reliability of the VPAD-01 test itself under full load is GitHub #1026.
