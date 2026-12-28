# `soos-settings` Crate — Catalogue of the Settings Page

## 1. Purpose

`soos-settings` (`crates/settings`) holds the Settings page of the desktop app as data (GitHub #920): the eleven
sections, their groups and 93 rows, and for each row its words, its control, where its value is stored, what it needs,
what goes off with it, what a change asks first and the words that find it. Pure functions read the values from the
text of the settings files and answer from all of them together. `soos-gui` draws the page from it; the later command
of `soos-admin` that applies a list of changes finds the same rows by the same names.

It is a business crate: `#![forbid(unsafe_code)]`, workspace lints, no I/O, no clock, no process, no egui, no logging.
It depends on `toml` (to read a text that the caller read), on `toml_edit` (to change one, §2.5) and on `soos-protocol` (the daemon's own rule for the
contact of lost mode). Only `soos-gui` and `soos-admin-cli` may depend on it (matrix DUI59).

Numbers are whole numbers in the unit of their row: milliseconds, seconds, hundredths. No number of the catalogue is a
float, so a step and a comparison are exact.

## 2. Public API

### 2.1 The list (`src/catalogue.rs`, `src/sections/`)

| Item | Role |
|---|---|
| `SECTIONS` | The eleven `Section`s in the order of the page. A `Section` has a title, a sentence and `Group`s; a `Group` has a title and rows (`Entry`) |
| `entries()` | Every row, in that order |
| `entry(name)` | The row of a stable name, and also the ten keys that have no row and that rows depend on (`presence.enabled`, `flag.presence.disable`, `account.arrival`, `preview.remote_view`, `remote.rp_id`, …) |
| `Entry` | One row. `Entry::note(case)` gives its other sentences, `key()` the path of its key in the file |
| `Kind` | `Administrator` (waits for Save), `AdministratorNow`, `Own` (the person's files, at once), `Command` (to copy), `Information` |
| `Store`, `Form`, `Unit`, `Reads` | Where the value is, how it is written there, the unit of a number, how the owner of the file compares a word |
| `Control`, `Range`, `Choice` | What the person acts on: switch, stepper, slider, segments, menu, cards, field, a number that is only shown, or nothing |
| `Value` | `Switch`, `Number`, `Word` (one of the choices), `Text`, or `Other`: what the file holds and the page does not offer, kept and shown as it is |
| `accepts`, `written` | Whether the page offers a value, and how it is written in the file. `written` gives nothing for a value that is not offered |
| `Need`, `Condition`, `Fact`, `Blocks` | What must be so for a row to work, with the words for a row that is off and for one that is on, and what cannot be chosen until then. A `Fact` is what the page finds about this PC besides the settings |
| `Question`, `When` | What a change asks before it is carried out. "No" is the first answer |
| `Command` | Lines to copy, for turning the row on, off, or at any time. The app never runs them |

A stable name never changes once it is released: `soos-admin` and its trace use it. A key of `daemon.toml` has its path
(`pipeline.thresholds.match_threshold`), a key of the person's files begins with `remote.` or `lights.`, a file of
`/etc/soos` with `flag.`, a service of the person with `unit.`, a preference of the app with `app.`.

### 2.2 Reading (`src/read.rs`)

| Item | Role |
|---|---|
| `read_daemon(text, &Account)` | Every value of `daemon.toml` for one account: `[preview] allowed_uids` and `[proximity] tap_unlock_user` name accounts |
| `read_remote(text)` | Every value of `remote.toml`. `rp_id` is read as "there" or "not there" only |
| `read_lights(text)` | Every value of `lights.toml` |

A key that is missing has the default of its owner. A text that is not TOML gives nothing, and a key of the wrong type
gives nothing for that row: the value is then unknown, never a default. A number or a word that the page does not offer
stays as it is (`max_attempts = 7`, `match_threshold = 0.525`).

### 2.3 Everything together (`src/known.rs`, `src/change.rs`)

`Known` holds the values and the facts that were found; what is missing is unknown.

| Item | Role |
|---|---|
| `state(entry)` | `State::Unknown`, `Is(value)`, `Paused` (on, but it cannot work, with the reason and a command), `Closed` (cannot be turned on yet, with what is missing), `Plain` (the row holds no value). A need that is not known is not said to be missing |
| `value`, `on`, `met` | The value of a row, whether it is on, whether a need is met; `None` when that is not known. `arrival` is on only when the flag file, the settings of the service and the choice of the account agree |
| `blocked(entry, to)` | The need that keeps one value from being chosen |
| `has_row`, `range`, `title`, `sentence`, `shown`, `section_state` | What depends on this PC: the row of GNOME, a range narrowed by another key, the time over which face checks are counted, the longest pause, a value in words, the word beside a section |
| `questions(entry, to)` | The questions of a change |
| `follows(entry, to)` | The changes written with it: what cannot stay on goes off, a mode of the key brings the time that it needs, and the sum shown as "Refused photos before the password" stays the same. Nothing is ever turned on. A change can be one of another file: `[preview] remote_view` goes off with `remote.camera_view` |
| `offers(entry, to)` | Changes that go well with it and that the person decides: more face checks for a shorter look, "Never" for lost mode when soos stops seeing the passwords |
| `Entry::lowers(from, to)` | Whether the change lowers a protection, worked out from the two values, never from a mark. When the present value is not known, every value but the most protective one does |
| `Entry::by_hand(to)` | How to write the value without the app. Nothing for the six rows that only a command writes in its marked block (`soos-admin absence-lock`, `sonar`, `key-unlock`): their `commands` have it |

A change that lowers a protection and has no question of its own is asked with the general words of the page.

### 2.4 Search (`src/search.rs`)

`search(text)` gives the rows whose title, sentence or words hold every word of the text, by section, in the order of
the page. Two rows have the title "Wait before locking": a result says its group when its title is not alone.

### 2.5 Writing (`src/edit.rs`)

`edit(text, &[Change])` gives the text of `remote.toml` or `lights.toml` with other values. It edits, it does not
render: comments, order, unknown keys and the tables of the person stay byte for byte, a key that is there keeps
its place, a new one goes above the first table. The new text is read again, and `EditError::NotReadable` is
the answer unless exactly the asked keys moved. `EditError::NotOffered` refuses a value that the page does not offer, two
files at once, a file of the administrator, and a key without a row for anything but "off" (`intruder_alarm = true`
is always written by the person). Nothing here opens a file: the caller writes the text.

`edit_daemon(text, &[Change], &Account)` does the same for the free keys of `daemon.toml`, and for the rows of section 3 that
name an account. The keys of the marked blocks are refused: `soos-admin` writes those with its own functions.

### 2.6 The list of Save (`src/request.rs`)

Both sides of `soos-admin settings apply` use this file, so the page offers nothing that the command refuses.

| Item | Role |
|---|---|
| `savable(entry, to)` | The closed list of what the administrator password can change from the page |
| `Asked` | A row, the value that the page showed, and the new one |
| `encode`, `decode` | The list as TOML, at most 16 KiB and 64 changes. Anything that is not understood refuses the whole |
| `Answer` | What the command did, as its one line `soos-settings: …` |
| `Known::put` | A value on top of what was read: a draft is read like the real thing |

## 3. Rows That Are More Than One Key

The writer of a change must know these; the catalogue only reads them.

| Row | What it stands for |
|---|---|
| `flag.*` | The file is there: the row is off |
| `arrival` | Off: the flag file only, never `[presence] enabled = false`. On: no flag file, `[presence] enabled` true or absent, and the choice of the account (`soos-enroll presence on`) |
| `preview.allowed_uids` | On: `[preview] enabled = true` and the account in the list. Off: the account leaves the list, and `enabled` becomes false when it is empty |
| `proximity.tap_unlock` | `tap_unlock` and `tap_unlock_user`, always together. On for another account is read as `Other` |
| `remote.camera_view` | Also `[preview] enabled`, `remote_view` and the account in `allowed_uids`: that part first |
| `remote.locate` | Also an entry of the GeoClue configuration, once |
| `hwkey.mode`, `hwkey.lock_on_removal` | Also the file `50-soos-hwkey-fido2.conf` of the service |
| `hwkey.plain_stick` | Also the file `50-soos-hwkey-stick.conf` |
| `pipeline.inference_intra_threads` | "Automatic" is the missing key, so `written` gives nothing for it |
| `pipeline.face_backoff.password_required_vetoes` | The file holds how many more than `free_vetoes`; the page shows the sum |

## 4. Changing a Row

The catalogue repeats defaults and ranges that live in other crates. Two kinds of texts keep both sides equal:

- `crates/settings/tests/catalogue.txt` is the page in words, row by row;
- `crates/settings/tests/parsers/daemon.txt`, `remote.txt` and `lights.txt` hold everything that the page can write,
  value by value with what goes with it, and one step more, each with the answer of its owner: accepted, warned or
  refused.

`soos-settings` proves that they are the texts of its catalogue. `soos-daemon`, `soos-remote` and `soos-lights` give
every text to their real parser (`settings_catalogue_tests.rs` in each), and
`tests/invariants/src/settings_catalogue_contract.rs` compares every number with the constant of its owner. When the
catalogue gives another text than the one that is kept, the test of `soos-settings` writes it under `target/tmp` and
names the file: read the difference, copy it over the old one, then run the owners.

```sh
cargo test --locked -p soos-settings
cargo test --locked -p soos-daemon --all-features --test it settings_catalogue
cargo test --locked -p soos-remote --all-features --test it settings_catalogue
cargo test --locked -p soos-lights --test settings_catalogue_tests
cargo test --locked -p soos-invariants settings_
```
