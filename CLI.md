# TraceForge

TraceForge records a real user flow in a web application through the Chrome DevTools Protocol. From that recording
it generates a Playwright test project. The project replays the flow, and every API call the page makes is answered
from the recording. The backend is never contacted. A call the recording has no answer for is refused and reported.
`traceforge verify` then runs the project and says, from evidence, whether the replay reproduced the recording.

Platform: Windows 11 with Google Chrome only. Status: suitable for internal use, not yet for a beta (see
[docs/DAY7.md](docs/DAY7.md), section 8). There is no packaged binary; build it from source.

The full specification, decisions and evidence are in [docs/DESIGN.md](docs/DESIGN.md). Large parts of DESIGN.md
sections 4 and 5 describe the planned product (a local UI, `analyze`, `export`, session bundles). The "As built"
notes there, and this README, describe what exists.

## What TraceForge guarantees

- **No fetch/XHR call reaches a server during replay.** The generated route helper (`traceforge-routes.ts`) answers
  each call from the recorded fixtures, or fails it and reports it. It has no code path that passes such a call on.
  One known exception lies outside the helper: while Playwright closes the browser context at the end of a test,
  requests the page still makes are held by Chrome and never reach the helper. On one Chrome build such a request
  reached the server (see [Known limitations](#known-limitations)).
- **Only the application's own files are fetched**, and only with GET from the base URL. A path under one the
  recording shows used by API calls is refused, unless the recording saw that exact path as an application file.
  Other origins are blocked. Server-sent events, beacons, WebSockets, other windows or tabs, and redirects to
  another origin or to a refused path are refused.
- **No locator is guessed.** A step is generated only when Playwright's own selector engine (vendored from
  `playwright-core` 1.65.1) resolved the locator to exactly the element acted on. At replay each step proves that
  the element it found is the recorded one (tag, attributes, text, position) before it acts on it.
- **Nothing is left out silently.** A recorded action that could not be generated becomes a step that throws, with
  the reason. An API response whose body was not recorded is listed, and the test fails if the page asks for it.
- **`passed` means every check ran and held.** Anything checked and wrong is `failed`; anything that could not be
  checked is `incomplete`. A session recovered from an interrupted recording is never `passed`.

What this does not mean:

- The replay is not completely hermetic. TraceForge does not record the application's own files. You serve the
  frontend; it must be the same build, or one the recording still fits.
- A pass means the recorded interaction and traffic were reproduced, not that the application is correct. No
  application assertions are generated.
- TraceForge controls what the page asks for, not what Chrome itself does. Chrome's own connections are outside page
  routing (see [Known limitations](#known-limitations)).
- Redaction is best effort (see [Secrets and redaction](#secrets-and-redaction)).

## Requirements

- **Windows 11.** Capture and replay use Windows pipes and job objects (`windows-sys`).
- **Rust**, stable, MSVC toolchain. The spike report records Rust 1.99.1 (MSVC).
- **Node.js and npm** on `PATH`. `traceforge verify` starts `node`. The test suite also imports a `.ts` file
  straight into Node (`crates/tf-codegen/tests/drive-routes.mjs`), so it needs a Node.js that runs TypeScript files
  without a flag. The spike report records Node 24.20.
- **Google Chrome**, installed. `traceforge record` looks for
  `C:\Program Files\Google\Chrome\Application\chrome.exe`, then `C:\Program Files (x86)\Google\Chrome\Application\chrome.exe`;
  set `TF_CHROME` to use another `chrome.exe`. Generated projects use `channel: 'chrome'`, so replays run on the
  Chrome that is installed.
- **`@playwright/test` 1.65.1.** The recorder checks locators with the 1.65.1 engine, a generated project pins
  that version, and `traceforge verify` refuses to run another one. The repository's tests expect it in
  `spikes/replay/node_modules`; `spikes/replay/package-lock.json` pins 1.65.1:

  ```powershell
  Set-Location spikes\replay
  ```

  ```powershell
  npm ci
  ```

## Build and install

```powershell
cargo build --release
```

The binary is `target\release\traceforge.exe`. To put `traceforge` on your `PATH` (in `%USERPROFILE%\.cargo\bin`):

```powershell
cargo install --path crates/tf-cli
```

`traceforge` with no arguments, or with a bad command line, prints the usage and exits with code 2.

## Usage

The flow is: record, generate, install Playwright in the project, verify.

```powershell
traceforge record http://localhost:3000
```

```powershell
traceforge generate "$env:LOCALAPPDATA\TraceForge\sessions\<session-id>"
```

```powershell
traceforge verify "$env:LOCALAPPDATA\TraceForge\sessions\<session-id>\playwright" --base http://localhost:3000 --playwright D:\path\to\node_modules
```

`record` prints the session directory. Leave out `--playwright` after running `npm install` in the project folder.

### `traceforge record`

```
traceforge record <url> [--out <dir>] [--headless] [--duration <seconds>]
```

| Argument | Meaning |
|---|---|
| `<url>` | Where the recording starts. Must begin with `http://` or `https://` |
| `--out <dir>` | Data directory. It holds `sessions\` and `profiles\`. Default: `%LOCALAPPDATA%\TraceForge` (the temp directory if `LOCALAPPDATA` is not set) |
| `--headless` | Run Chrome headless (`--headless=new`) |
| `--duration <seconds>` | Stop after this many seconds (a number, 0 or more). Without it, stop with Ctrl+C or by closing the browser |

What happens:

- Chrome starts with a fresh, empty profile. TraceForge talks to it over a pipe (`--remote-debugging-pipe`); no
  debugging port is opened. The profile holds the site's real cookies, so it is deleted when the recording stops.
  Profiles left by a recorder that crashed are deleted at the next start.
- `traceforge` puts itself in a kill-on-close job object before it starts anything, so the browser never outlives it.
- Every record is redacted before it is written. The session is written to
  `<out>\sessions\<millis>-<pid>\session.ndjson`.
- At the end it prints a summary: records, API exchanges, secrets replaced, API responses that were **not**
  recorded (a test cannot replay them), how each action's locator was verified, and WebSockets opened.

What is recorded: clicks, fills (typing is collected into one fill of the final value), select, check, uncheck,
Enter in a text field, navigations, and fetch/XHR calls with their bodies. File uploads and multi-selects are
flagged as unsupported and not recorded. WebSocket traffic is not recorded; its use is flagged.

Exit codes: 0 recorded, 1 failed, 2 bad command line.

### `traceforge recover` and `traceforge discard`

A recording that was interrupted before it was finalised (only `session.partial.ndjson` in its directory) is
quarantined: nothing can generate from it. `record` lists such sessions in its summary.

```
traceforge recover <session-dir>
traceforge discard <session-dir>
```

`recover` rebuilds a usable session, flagged as recovered: its final redaction ran without the recorder's memory of
the secrets it had seen, so review it before sharing it. `discard` deletes the interrupted recording. Exit codes:
0 done, 1 failed.

### `traceforge generate`

```
traceforge generate <session-dir> [--out <dir>] [--allow-recovered]
```

| Argument | Meaning |
|---|---|
| `<session-dir>` | One session's directory, `<data dir>\sessions\<session-id>` |
| `--out <dir>` | Where the project is written. Default: `<session-dir>\playwright`. A folder that is not empty and holds no `traceforge-report.json` is refused |
| `--allow-recovered` | Generate from a recovered session. The result is `UNTRUSTED`, never `COMPLETE` |

The first line of the output is the status:

| Status | Meaning | Exit code |
|---|---|---|
| `COMPLETE` | Every recorded action is a step and every API call has its recorded answer | 0 |
| `INCOMPLETE` | A project was written, but parts of the recording are not in it; the test fails where they belong | 3 |
| `UNTRUSTED` | Generated from a recovered session at your request | 3 |
| `BLOCKED` | Nothing was generated; the reasons are listed | 1 |

A bad command line exits with 2. Generating does not run the test. Generating again removes the earlier project
files and its `traceforge-replay.json`. A `README.md` or `.gitignore` that you wrote yourself (its first line does
not contain `Generated by TraceForge`) is kept.

### `traceforge verify`

```
traceforge verify <project-dir> [--base <url>] [--playwright <node_modules>] [--timeout <seconds>] [--allow-recovered]
```

| Argument | Meaning |
|---|---|
| `<project-dir>` | A project written by `traceforge generate` |
| `--base <url>` | Where the application's own files are served; only its origin is used. Default: the origin of the recorded start URL. Something must accept a connection there within 2 seconds, or the replay is blocked |
| `--playwright <node_modules>` | A `node_modules` folder holding `@playwright/test`. Default: `<project-dir>\node_modules`. Its version must be the one that checked the locators (1.65.1) |
| `--timeout <seconds>` | Limit for the whole run, a number above 0. Default: 120. When it is reached, every process of the replay is ended |
| `--allow-recovered` | Replay a project generated from a recovered session. The result is never `passed` |

What happens: `verify` runs `node <node_modules>\@playwright\test\cli.js test --reporter=json` in the project,
inside a job object of its own, so that every process of the replay (node, the Playwright worker, Chrome) is ended
with it ([docs/WINDOWS-JOB-OBJECT.md](docs/WINDOWS-JOB-OBJECT.md)). Playwright's own output goes to
`%TEMP%\traceforge-verify-<pid>-<millis>` and is deleted afterwards. The verdict is written to
`traceforge-replay.json` in the project, and a summary is printed. Nothing is downloaded.

| Status | Exit code |
|---|---|
| `PASSED`: the replay reproduced the recording and every check held | 0 |
| `INCOMPLETE`: nothing checked was wrong, but part of the recording could not be checked | 3 |
| `FAILED`: the replay ran and did not reproduce the recording | 1 |
| `BLOCKED`: the replay could not start (no project, Playwright missing or another version, nothing at the base URL, a recovered session without `--allow-recovered`) | 1 |

A bad command line exits with 2.

## The generated project

| File | What it is |
|---|---|
| `flow.spec.ts` | The test, `recorded flow`: one `test.step` per recorded action, in recorded order |
| `flow.fixtures.json` | The recorded API calls and their answers |
| `traceforge-routes.ts` | The replay helper: answers calls from the fixtures, refuses the rest, proves each step's target |
| `playwright.config.ts` | `baseURL` from `TF_BASE` (default: the recorded origin), `channel: 'chrome'`, test timeout 60 s, action timeout 10 s, navigation timeout 15 s, 1 worker, no retries, service workers blocked |
| `package.json` | Pins `@playwright/test` to the version that checked the locators |
| `README.md` | How to run this project, the steps that were not generated, the secret steps |
| `.gitignore` | `node_modules/`, `test-results/`, `playwright-report/`, `blob-report/`, `playwright/.cache/`, `traceforge-replay.json` |
| `traceforge-report.json` | Generation report: status, coverage, generated and blocked steps, fixtures, missing responses, warnings |
| `traceforge-replay.json` | Written by `traceforge verify`: the replay verdict |

Each generated step finds its element (waiting up to `TF_STEP_TIMEOUT_MS`, default 10,000 ms), checks it against the
recorded element, acts on that same element, then waits, bounded by the same limit, for the API answers the
recording attributes to the action with confidence. At the end the test waits, within the same limit, for every
required recorded call, and fails if any problem was recorded.

To run the project without TraceForge, serve the frontend, then in the project folder:

```powershell
npm install
```

```powershell
$env:TF_BASE = "http://localhost:3000"
```

```powershell
npx playwright test
```

A plain Playwright run gives Playwright's verdict on the test. Only `traceforge verify` judges the run against the
recording and writes `traceforge-replay.json`. The project's own README lists the failure messages and what each
one means.

## What `traceforge-replay.json` reports

| Field | Content |
|---|---|
| `status` | `passed`, `failed`, `incomplete` or `blocked` |
| `replay_verified` | True only for `passed` |
| `session`, `trust`, `generator_version` | The session id, `finalized` or `recovered`, and the generator version |
| `playwright_version`, `base_url` | What ran, and against what |
| `blocked_reasons` | Why the replay could not start (empty unless `blocked`) |
| `executed_actions`, `verified_actions`, `failed_actions`, `missing_actions` | Steps run; steps whose element was proven to be the recorded one; steps that failed, with the kind and error; recorded actions not run (not generated, or the replay stopped first) |
| `locator_failures`, `timeouts` | Failed steps caused by the locator; waits and runs that ran out of time |
| `expected_requests`, `matched_requests`, `served_fixtures`, `missing_fixtures`, `unexpected_requests` | Required recorded calls; calls the page made that were recorded ones, with counts; calls with no replayable answer or never made; calls refused (no recorded answer, ambiguous, one too many, not allowed) |
| `external_requests` | What went to a server: fetch/XHR calls passed on (always 0), the application's files fetched from the base URL and which of them the recording did not see, refused requests, other origins blocked |
| `documents` | The documents expected and loaded, and whether they were compared |
| `failures`, `gaps`, `warnings`, `evidence` | What was checked and wrong; what could not be checked; other findings; what supports the status |
| `checks` | Four kinds of checking kept apart: `interaction_replay`, `network_fixture_verification`, `recorded_state_verification`, `application_assertions` (always none) |
| `timing_ms` | Start-up, execution, stop and total times |

A value supplied in a `TF_SECRET_*` variable is replaced with `{{secret:supplied}}` before the report is written.

## Secrets and redaction

While recording:

- Records are redacted before anything reaches the disk. Authorization headers, cookies, fields with sensitive
  names (password, token, API key, session id, CSRF, card number and others) and token-shaped values are replaced
  by placeholders such as `{{secret:<id>}}`. The same secret gets the same placeholder. Unknown high-entropy values
  are replaced whether or not they are labelled.
- A secret first seen unlabelled and named later is scrubbed from records already written, during the recording
  and again when the session is finalised.
- A secret field (a password input, or a field whose name, id or autocomplete looks sensitive) never sends its
  value out of the page.
- Redaction is best effort. A secret in plain words inside an unnamed field is not detected. Review a session
  before you share it. A recovered session gives a weaker guarantee.

At replay:

- A fill of a secret field becomes `process.env.TF_SECRET_STEP_n ?? "tf-redacted"`, where `n` is the step number.
  The project's README lists those steps. Without the variable the test types the stand-in `tf-redacted`.
- Other redacted values are typed as their placeholder text. A step whose locator quotes a redacted value is not
  generated.
- To supply a value for `traceforge verify`, set the variable in the same shell; `verify` passes its environment to
  the test. For example, in PowerShell 7, without echoing the value:

  ```powershell
  $env:TF_SECRET_STEP_3 = Read-Host -MaskInput "value for step 3"
  ```

- Playwright's snapshot of a failed page records every field's value. While any `TF_SECRET_STEP_n` is set, the
  generated `playwright.config.ts` sets Playwright's `PLAYWRIGHT_NO_COPY_PROMPT=1`, so no snapshot is taken.
  `verify` sets the same switch and adds `--trace off` when any `TF_SECRET_*` value is set.

Not covered, so a supplied secret can still reach the disk:

- a trace you switch on (`--trace on`, or `trace` in the config), which records typed values and the requests the
  page sends;
- an assertion you add on such a field, which prints the field's value when it fails;
- screenshots and videos (untested);
- `verify`'s temporary folder, if `verify` itself is killed.

Keep `test-results/` and `playwright-report/` to yourself.

## Environment variables

| Variable | Read by | Meaning |
|---|---|---|
| `TF_BASE` | `playwright.config.ts` | Where the application's files are served. Default: the recorded origin. `verify` sets it to the base origin it checked |
| `TF_STEP_TIMEOUT_MS` | `traceforge-routes.ts` | How long a step waits for its element and for each recorded answer. Default 10000 |
| `TF_SECRET_STEP_n` | `flow.spec.ts`, `playwright.config.ts`, `verify` | The value typed into the secret field of step `n` |
| `TF_REPLAY_LOG` | `traceforge-routes.ts` | A file the helper appends its log to (steps, requests, problems). `verify` sets it to a temporary file; a plain run without it writes no log |
| `TF_CHROME` | `record`, tests | Path to `chrome.exe`, in place of the default install locations |
| `LOCALAPPDATA` | `record` | Holds the default data directory `TraceForge` |
| `PLAYWRIGHT_NO_COPY_PROMPT` | Playwright | Set by the generated config and by `verify` while a secret is supplied; you do not set it |
| `NODE_PATH` | node | Set by `verify` to the `node_modules` folder in use |

Test-only variables:

| Variable | Meaning |
|---|---|
| `TF_REFERENCE_TODO` | The todo application's checkout, needed by `reference_flow_t1` |
| `TF_PRESS_HOLD_MS` | Hold each press of a reference workflow this many milliseconds (the press-boundary runs use 50); unset, presses are fast |
| `TF_SOAK_SECS` | Soak length, default 1800 s |
| `TF_DIAG` | Extra diagnosis in the Cypress RealWorld App reference runs |
| `TF_DRIVE_BUDGET_MS` | Shortens the 120 s budget of a scripted drive; never lengthens it |
| `TF_PUBLIC` | Another folder of pages for the test server |

`TF_OBSERVER_OUT` and `TF_OBSERVER_RUN` (for `reference-t1/observer.cjs`), and `TF_TEST_PROFILES`, `TF_STUCK_CHILD`,
`TF_JOB_HELPER`, `TF_JOB_MARKER` and `TF_SQLITE_CHILD`, are set by tests for their own helper processes.
`TF_MODE`, which DESIGN.md section 5.7 plans, does not exist.

## Repository layout

| Path | What it is |
|---|---|
| `crates/tf-model` | Session data types and schema version; no I/O |
| `crates/tf-redact` | Redaction: rules, high-entropy detection, final scrub; `Redacted` is the only thing a store accepts |
| `crates/tf-capture` | Chrome launch over a CDP pipe, job object, locked throwaway profiles, network and body capture, the in-page recorder (`recorder.js`), the vendored Playwright selector engine (`vendor/`), and a `testkit` feature for tests |
| `crates/tf-store` | `SessionStore`: the file backend the CLI uses, a SQLite backend, the contract test both pass, recover and discard |
| `crates/tf-analyze` | Attribution of requests to actions, replay blockers, step blockers, clock-valued request fields; pure |
| `crates/tf-codegen` | The generator: a session in, the project files and `traceforge-report.json` out; pure and deterministic. `assets/` holds the route helper and the generated README template |
| `crates/tf-verify` | Runs a generated project in its own job object, judges the replay, writes `traceforge-replay.json` |
| `crates/tf-cli` | The `traceforge` binary: `record`, `generate`, `verify`, `recover`, `discard` |
| `docs/` | `DESIGN.md` (specification, decisions, evidence ledger), `SPIKES.md`, daily reports `DAY1.md` to `DAY8.md`, `WINDOWS-JOB-OBJECT.md` |
| `docs/proposals/` | Designs: page liveness detection (not implemented), press-time locator checks (implemented as the press boundary), the reference flows (a draft) |
| `docs/validation/` | Dated validation reports: the press boundary phases A and B, the test-helper deadlines, the A29 investigation |
| `crates/tf-cli/tests/reference-t1/` | Harness for the T1 reference flow on the todo application: setup, seed, observer, check, frozen expectations |
| `spikes/` | The validation spikes, outside the workspace and not product code. `spikes/app` is the test application the tests serve; `spikes/replay` holds the Node modules the tests use; `spikes/day8` holds research scripts |
| `scripts/vendor-playwright-engine.mjs` | Copies Playwright's selector engine into `crates/tf-capture/vendor/`; run it again after changing the Playwright version |

## Running the tests

Before the first run, install the Node modules (see [Requirements](#requirements)). The tests start real Chrome
and Node servers.

```powershell
cargo test --workspace --no-fail-fast
```

- The test servers listen on `localhost` ports in the range 4441 to 4706. Those ports must be free.
- Tests write their files under `%TEMP%\tf-tests\`.
- The Node parts of the suite: `crates/tf-capture/tests/check-locators.mjs` resolves recorded locators with the
  real Playwright library in Chrome; generated projects are loaded with `playwright test --list`; the replay tests
  run `traceforge verify` with `--playwright` pointing at `spikes/replay/node_modules`. All of these use that folder.
  `crates/tf-codegen/tests/drive-routes.mjs` runs the generated route helper without a browser.
- One area at a time, for example `cargo test -p tf-capture --test boundary -- --nocapture` (the press boundary),
  `cargo test -p tf-capture --test press` or `cargo test -p tf-cli --test replay`.
- The last full run recorded in the docs (DESIGN.md ledger, 2026-11-22): 231 passed, 0 failed, 13 ignored. The run
  before it had one failure in `deadlines.rs`, whose cause was not established.

Ignored tests, run on purpose and alone:

| Test | How to run it |
|---|---|
| Recorder overhead (A13) | `cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture` |
| 30-minute soak (A14) | `cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture` (`TF_SOAK_SECS` changes the length) |
| Reference flow T1 (todo application) | `cargo test -p tf-cli --test replay reference_flow_t1 -- --ignored --nocapture`, with `TF_REFERENCE_TODO` set to a checkout of `docker/getting-started-app` at `6b025fc`, Node 24, and port 3000 free. Setup: [crates/tf-cli/tests/reference-t1/README.md](crates/tf-cli/tests/reference-t1/README.md) |
| Cypress RealWorld App workflows (diagnostics) | One at a time: `cargo test -p tf-cli --test replay <name> -- --ignored --nocapture --exact`, for `independent_reference_application`, `independent_reference_payment_flow` and `reference_drive_deadline_fails_the_workflow_and_leaves_nothing_running`. Needs `reference/rwa` (not in the repository; `.gitignore` excludes `reference/`) at commit `0729f68`, built, and ports 3000 and 3001. `TF_PRESS_HOLD_MS=50` holds each press |
| Replay process cost | `cargo test -p tf-cli --test replay replay_process_lifecycle_cost -- --ignored --nocapture` |
| Investigations that print tables | `cargo test -p tf-capture --test investigate -- --ignored --nocapture --test-threads=1` |
| File against SQLite storage cost | `cargo test -p tf-store storage_cost -- --ignored --nocapture` |

`recorder_child` and `stuck_child` are also ignored: they are helper processes that other tests start.

The repository is not rustfmt-clean, and `cargo fmt` would rewrite most of it; new code follows the style of the
file it is in.

## Known limitations

- Windows 11 and Google Chrome only. macOS, Linux, Edge and Firefox are out of scope.
- You serve the frontend. The replay depends on it being the build the recording fits.
- Locator coverage. Where the page changes the element being pressed, an action can stay unresolved and its step is
  not generated: a missing locator is preferred to a wrong one. The click that ends a press, and the `change` of the
  field the press blurs, are verified only by a check made before the press began (DESIGN.md A30, rev 17, with the
  press boundary of revs 18 and 20). This also covers a press released on a sibling. A check made after pointer-down
  never verifies them, and untrusted pointer events are ignored. On synthetic pages the press boundary turned 24
  wrong verified locators into 0, and left 27 results that had been right `unresolved`. On the Cypress RealWorld
  App, the first workflow has 13 of 13 steps verified and its replay passes; the second has 8 of 10. A clickable
  element with no role or test id gets no check ahead of the action, and is often unresolved.
- Typing is replayed as one fill of the final value. A page that calls the API while you type (a search box) made
  calls when recorded that the replay will not make, so it fails.
- One page only: another window or tab is refused. Steps inside frames are not generated; what happens inside a
  cross-origin frame is not recorded. Cross-origin replay is not validated.
- WebSocket and server-sent event traffic is not recorded and is refused at replay. File uploads and multi-selects
  are not recorded. Only Enter is recorded as a key press.
- An API call answered by a redirect is not replayed. Requests that are not fetch/XHR and not a GET for the
  application's files (form posts, beacons) are not recorded and are refused.
- Each recorded API call is answered as often as it was recorded (background polling excepted); one call too many
  is refused. Two recorded calls that differ only in redacted values cannot be told apart, so neither is served.
- No application assertions are generated.
- Redaction is best effort.
- The recorder's liveness check asks Chrome's main process. A page that is stuck while Chrome answers is not
  detected. A design exists, not implemented: [docs/proposals/page-liveness-detection.md](docs/proposals/page-liveness-detection.md).
- Replays run on the installed Chrome, so a Chrome update can change their behaviour. The replay isolation test
  `api_traffic_has_no_way_out_of_a_replay` failed at its `poll-through-teardown` case on Chrome 159.0.8154.13 only;
  it passes on 158.0.8127.36 and 159.0.8154.34. The test is kept as it is.
- Chrome's own traffic is not controlled. On 2026-11-23, Chrome's network service, started by the generated
  `channel: 'chrome'` configuration, opened TLS connections to `2001:4860::/32` port 443 in every observed run,
  outside page routing. So "no request leaves the machine" (acceptance criterion A3) is not met
  ([docs/proposals/reference-flows.md](docs/proposals/reference-flows.md), section 1).
- Recorder page-load overhead (acceptance criterion A13) is not accepted: it could not be measured on a prepared
  machine.
- The 2 ms limit on each recorder event handler (A29) is open. The project owner accepted an exception for the press
  boundary; four overruns of 2.00 to 2.30 ms are on record, cause not established.
- Of the five reference flows DESIGN.md section 8 calls for, only T1 has a test in the repository. Its ten-run
  acceptance has not been run, so A3 and A4 are not assessed.

## Licence

Apache-2.0. The vendored Playwright engine is Apache-2.0; see `crates/tf-capture/vendor/PLAYWRIGHT-LICENSE` and
`PLAYWRIGHT-NOTICE`.
