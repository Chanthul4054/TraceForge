# TraceForge — Day 5 Report

Date: 2026-11-16. Scope: cross-application validation, replay request policy, SQLite storage, A13.

**Day 5 is not complete.** Two of its five phases are done, one is done with an open question, and two did not reach their goal:

| Phase | State |
|---|---|
| 1. Second reference application | **Not done.** The application is chosen, cloned and installed. Building and running it was refused by the session's permission system. No recording was made |
| 2. Replay request policy | Done. 19 ways out tested in a real browser; 0 API requests reached a server. **One unexplained failure of the isolation check, once in 14 runs** (below) |
| 3. SQLite storage | Done. Same contract, 9 more tests. Not wired into the CLI |
| 4. A13 | **Still OPEN. Failed 5 of 5 today.** The Day 1 baseline commit fails the same way on the machine as it is now |
| 5. Tests and documents | Done. One unchanged timing test fails on the machine as it is now |

Product decision recorded (user, 2026-11-16): the user supplies the frontend build or a running frontend server. TraceForge does not record frontend files. Replay is: user-provided frontend, recorded API fixtures, backend unavailable, isolation checked independently. It is not described as completely hermetic.

## Commits

| Commit | Content |
|---|---|
| `d92fbff` | Replay request policy and its tests |
| `154014a` | SQLite backend, shared finalisation and recovery, copy between backends |
| (this report) | Counters that say what hit them, teardown test, DAY5.md, DESIGN.md rev 8, ledger |

## Phase 1: second reference application — blocked

**Chosen:** `cypress-io/cypress-realworld-app` at commit `0729f68`. It was not written for TraceForge and fits every point of the brief:

- React single-page app with client-side routing, several pages.
- Session login (cookies), sign-up, forms with validation.
- Express API with about ten route groups, on its own port (3001), data in a JSON file. No database server.
- Lists that load and change, notifications, modal dialogs.
- Supports Node 24, which this machine has.

**Done:** cloned into `reference/rwa` (git-ignored), dependencies installed with install scripts disabled (290 s, 960 packages), its one dependency patch applied.

**Blocked:** `vite build` was refused twice by the session's permission classifier ("Unauthorized Access"). I did not look for a way round it. Nothing was built, started or recorded.

**What it needs from you:** permission to run, inside `reference/rwa`: the frontend build, the API server (`ts-node backend/app.ts` on port 3001) and a static server for the build on port 3000. Or run them yourself and tell me the ports.

**What I expect to learn, and have not:** this app differs from the spike app in ways that matter to TraceForge and are untested:

- The API is on another origin than the page. Fixtures then hold full URLs. Preflight (OPTIONS) requests under interception are unverified.
- Client-side routing: the recorder records document loads only. Route changes made with the history API are not recorded and not checked.
- Component-library markup (generated class names, portals for dialogs).
- Framework re-rendering between the locator check and the action.

**Smallest alternative if it cannot be run here:** none that is honest. A second app written by me is not independent evidence.

## Phase 2: what can leave a replay

Audit of Day 4's helper, then the change.

| Way out | Day 4 | Day 5 |
|---|---|---|
| fetch / XHR | Answered from fixtures or refused | Same |
| `<img>`, `<script>`, `<link>`, frame, navigation to an API path | **Passed to the base URL** | Refused if the path is under a first path segment the recording shows used by API calls, unless that exact path was one of the application's files when recorded |
| EventSource | **Passed to the base URL** | Refused: server-sent events are not recorded |
| `sendBeacon` | Refused (not GET) | Refused, named as a beacon |
| Form POST | Refused | Same |
| WebSocket | Closed and reported | Same, on the whole context |
| Window or tab opened by the page | **Not intercepted at all** | Intercepted (routing moved from the page to the browser context) and reported as unsupported |
| Worker | Not tested | Intercepted; tested |
| Service worker | Blocked by configuration | Same; tested: the worker script is never fetched |
| Other origins | Blocked, listed | Same |
| Redirect answered by the frontend server | **Followed by the browser with no check** | Each hop fetched and checked first; refused if it leaves the origin or lands on an API path |
| Redirect answered to an API call in the recording | Not replayed | Same |

Rules, in order, for a request that is not fetch/XHR:

1. EventSource, beacon, WebSocket: refused wherever they point.
2. Another origin: blocked and listed.
3. Not GET: refused.
4. Path under an API root of the recording and not a recorded frontend file: refused.
5. Otherwise fetched from the base URL one hop at a time and handed to the page. Listed, with a note if the recording never saw it.

The generated test now carries the list of the application's own file paths as recorded (`const frontend = [...]`).

Legitimate files are not blocked: a script and an image the recording never saw, and a redirect to a file, all pass and are listed as "not seen in the recording".

Diagnostics show method, path, parameter names and resource type. Parameter values are elided.

### Evidence

`api_traffic_has_no_way_out_of_a_replay`: one recording, then the page tries each way on load, one replay each. The file server counts every `/api/` request it receives, whatever made it.

| Tried | Result | API requests received |
|---|---|---|
| image, script, stylesheet, frame, navigation to `/api/...` | refused (`api_like`) | 0 |
| EventSource, beacon | refused (`unsupported`) | 0 |
| form POST | refused (`unexpected`) | 0 |
| WebSocket | refused (`websocket`) | 0 |
| fetch from a worker | refused (`unmatched`) | 0 |
| `window.open('/api/...')` | refused, and reported as another window | 0 |
| fetch to the same server under another origin | refused (`unmatched`) | 0 |
| redirect to an API path, redirect to another origin | refused (`redirect`) | 0 |
| page calling the API every 3 ms through test teardown | refused (`unmatched`) | 0 |
| service worker, then a fetch | refused (`unmatched`); worker script never fetched | 0 |
| image from another origin | blocked, listed; replay passes | 0 |
| new script and image; redirect to a file | fetched, listed; replay passes | 0 |

19 cases, every one with 0.

### One unexplained failure

In one full workspace run, `reference_flow_replays_offline_and_is_verified` failed at its last isolation check (`replay.rs:278`: both counters must be 0 after the tampered replays). My output filter dropped the message, so I do not know which counter it was or what the request was.

- Not reproduced: 13 later runs of that test passed (alone, the replay file 8 times, all `tf-cli` tests 3 times, the final workspace run).
- Tested and ruled out: a polling page slipping a request out during teardown (0 in 4 runs at one request per 3 ms).
- Not ruled out: another process connecting to the trap's port (the trap counts any TCP connection).
- Both counters now record what hit them: the trap keeps the first bytes of each connection, the file server keeps the last API request with its user agent and referer. The next failure will say what it was.

Until it is explained, the claim "no API request reaches a backend" stands at 13 of 14 runs of that test, not at every run.

### Remaining gap

A non-fetch GET to an API path is refused only if the recording shows a fetch/XHR call under the same first path segment. An app whose only use of `/thumbs/...` is `<img>` tags served by its API would have those requests passed to the base URL. They are listed in the report. Not built: a way for the user to declare API prefixes.

## Phase 3: SQLite backend

`tf_store::sqlite::SqliteStore`. `SessionStore` and `SessionSink` are unchanged. The file backend stays.

- **Schema v1:** `sessions(id, state)` and `records(session_id, n, json)`. State is `partial` or `final`.
- **Finalisation, recovery, deletion:** one transaction each. A reader sees before or after. A killed process leaves the session as it was.
- **Shared logic:** attribution, settling pending actions, the final redaction pass and the recovery rebuild moved into one module (`steps.rs`) used by both backends. The file backend's 10 tests pass unchanged.
- **Migrations:** numbered by `PRAGMA user_version`, applied in one transaction. A database from a newer version is refused by name and left untouched. A migration that fails changes nothing.
- **Concurrency:** WAL mode; each sink and each call has its own connection; writers wait up to 5 s. A second session under an existing id is refused.
- **Scrubbed text leaves the file:** `secure_delete` plus emptying the write-ahead log after each scrub. Tested on the bytes of the database, its log and its index, not on query results.
- **Files into the database:** `tf_store::copy(from, to, id)` uses the contract only.

| Test | Result |
|---|---|
| `contract::check` against SQLite | passes (the same function the file backend passes) |
| Same recording through both backends | sessions equal |
| File session copied in, and back out | equal both ways; an existing session is not overwritten |
| Secret stored before it was named | in the database bytes before the scrub, absent after; same after finalisation; discarded session's bytes gone |
| Writer process killed with `abort()` mid-recording | finalised session intact; interrupted one quarantined, then recovered with all 500 records plus the two recovery records |
| Damaged row; abandoned finalisation | row dropped at finalisation; abandoned transaction publishes nothing and removes nothing |
| Migrations | fresh database at version 1; later version adds a column and keeps rows; newer database refused, bytes unchanged; failed migration rolled back |
| 4 writers and a reader at once | 300 records each, in order, none mixed; reader always sees the finished session whole |
| 5,000 records of 4 KB | loaded in order |
| Generator on a session from each backend | byte-identical output |

**Not done:** the CLI still records to files. `record` already talks to storage through the trait, but `generate`, `recover` and `discard` take a session directory. Switching needs a decision on how a session in a database is named on the command line.

### Cost against the file backend

Release build, 2 KB records, today's machine (see Phase 4 for its state).

| Records | Append, file | Append, SQLite | Finalise, file | Finalise, SQLite | Load, file | Load, SQLite | Size, file | Size, SQLite |
|---|---|---|---|---|---|---|---|---|
| 100 | 1.5 ms | 12.7 ms | 48 ms | 20 ms | 42 ms | 15 ms | 0.2 MB | 0.5 MB |
| 1,000 | 10 ms | 169 ms | 64 ms | 119 ms | 21 ms | 31 ms | 2.4 MB | 4.7 MB |
| 10,000 | 142 ms | 1,939 ms | 448 ms | 1,417 ms | 130 ms | 254 ms | 23.8 MB | 46.8 MB |
| 50,000 | 676 ms | 11,358 ms | 2,486 ms | 8,315 ms | 688 ms | 1,291 ms | 119 MB | 234 MB |

SQLite is slower and larger: about 0.2 ms per appended record against 0.014 ms, three times the finalisation time, twice the disk space (finalisation rewrites every row and the freed pages are not reclaimed). Nothing was tuned. Candidates if it matters: batched commits while recording, `VACUUM` after finalisation.

## Phase 4: A13

Criterion unchanged: at most +10 ms median page load and +2 ms per API call; accepted only after ten consecutive valid idle invocations. Baseline unchanged (`9b05183`, tag `perf-baseline-day1`).

| Run | CPU load | Baseline page load | Added | Per call |
|---|---|---|---|---|
| Current code, 5 invocations | 0 to 2% | 20.0 to 22.5 ms | **+16.7, +20.5, +19.2, +18.3, +18.3 ms: failed 5 of 5** | +0.95 to +1.21 ms |
| Tagged Day 1 baseline commit, 3 invocations, same hour | idle | 19.8 to 21.3 ms | +18.3, +15.2, +16.8 ms: failed 3 of 3 | +1.06 to +1.15 ms |
| Day 1 record, for comparison | 0 to 6% | 9.7 to 9.8 ms | +8.6 to +10.4 ms | +0.38 to +0.53 ms |

- The page load without any recorder takes twice as long today as on Day 1. The commit that passed 7 of 8 on Day 1 fails 3 of 3 today.
- The recorder code has not changed since Day 3 (`git diff` on `tf-capture` shows test helpers only).
- So today's figures say the machine is slower, not that the recorder regressed. They are not valid acceptance runs either way.
- Other signs of the same state: replay startup 2.2 s against 0.9 s this morning; an unchanged redaction timing test now takes 6.2 to 6.6 s against its 5 s limit.
- The test's "idle" check reads CPU load only, and that read 0 to 2%. It does not detect this state. I did not change the test.

**A13 stays OPEN.** Ten consecutive valid idle runs were not obtained. Cause of the slowdown not found (power plan reads "Turbo", on mains power, Chrome 157 as before).

## Tests

`cargo test --workspace --no-fail-fast`, final run: **196 passed, 1 failed, 8 ignored.** An earlier run the same day: 195 passed, 2 failed.

| Failure | Cause |
|---|---|
| `tf-redact: one_body_with_thousands_of_new_tokens_is_fast` (both runs) | 6.2 to 6.6 s against a 5 s limit, also 3 of 3 reruns. Code unchanged since Day 3; it passed in every Day 4 run. Not changed, not relaxed |
| `tf-cli: reference_flow_replays_offline_and_is_verified` (earlier run only) | The unexplained isolation failure above. Passed in the final run and 12 others |

New tests: 9 in `tf-store` (1 more ignored: the cost measurement), 1 in `tf-codegen`, 1 in `tf-cli` (19 cases).

Existing expectations changed: none. The Day 4 replay tests pass with the stricter policy as they were written, apart from added diagnostic text in three assertion messages.

## Known limitations

1. Everything in DAY4.md still holds, except its limitation 2 (non-fetch API GETs), which is now narrowed to the gap described under Phase 2.
2. No evidence beyond the spike app.
3. The isolation check failed once without explanation.
4. SQLite is not used by the CLI and is slower than files.
5. A13 open; the machine's state today makes timing results unusable.
6. `reference/rwa` (about 1 GB with dependencies) is on disk, git-ignored, unused.

## Needed from you

1. Permission to build and run the reference application, or run it yourself (Phase 1).
2. A13 needs the machine back in its Day 1 state. A reboot is the first thing I would try.
3. How a session in a database is named on the command line, before the CLI switches.

## Reproduce

```
cargo test -p tf-cli --test replay api_traffic -- --nocapture
cargo test -p tf-store
cargo test -p tf-store --release storage_cost -- --ignored --nocapture
cargo test -p tf-codegen the_storage_backend
cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture
cargo test --workspace --no-fail-fast
```
