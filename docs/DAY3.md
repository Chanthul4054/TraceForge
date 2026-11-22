# TraceForge — Day 3 Completion Report

Date: 2026-11-16. Scope: the Playwright test generator.

**No generated test has been run.** Everything below is about what is generated and what is reported. Whether a generated test passes is Day 4.

Full suite: 175 passed, 0 failed. A13 stays OPEN. The Day 1 performance baseline was not touched. Day 4 not started.

## Commits

| Commit | Content |
|---|---|
| `935e289` | `tf-codegen`: project and fixtures from a session, every blocker explicit |
| `9ae981f` | CLI `generate`; JSON request bodies matched by content |
| (this report) | DAY3.md, DESIGN.md rev 6, ledger |

## Files

| File | What |
|---|---|
| `crates/tf-codegen/src/lib.rs` (new) | The generator: `generate(&Session, &Options) -> Generation` |
| `crates/tf-codegen/assets/traceforge-routes.ts` (new) | The route helper copied into every generated project |
| `crates/tf-codegen/tests/generate.rs`, `drive-routes.mjs` (new) | 19 tests on the generated files |
| `crates/tf-cli/src/generate.rs` (new), `main.rs`, `lib.rs` | `traceforge generate <session-dir> [--out <dir>] [--allow-recovered]` |
| `crates/tf-cli/tests/generate.rs` (new) | 2 tests through the binary |
| `docs/DESIGN.md` | Roadmap rev 6, §5.7 "as built", ledger rows |

Nothing in `tf-model`, `tf-store`, `tf-analyze`, `tf-redact` or `tf-capture` changed.

## Discrepancies with DESIGN.md found before starting

1. **Roadmap.** DESIGN.md had templating, volatile fields, captures and noise classes on Day 3 and the generator on Day 4. The brief made Day 3 the generator. Those analysis features do not exist; the roadmap is updated (rev 6) and they move to Day 4.
2. **§5.7 features not built:** live mode, `.env.example`, frozen clock.
3. **§5.7 says a step waits with `waitForResponse`.** Built instead: the step waits for the specific recorded answer to be served (`tf.served(id)`), which ties a step to exactly the call the recording attributes to it.
4. **Locator code.** `Locator.code` is text that came from the page. It is shown only inside the step's title (a string literal). The step itself runs the engine's own selector: `page.locator("internal:role=button[name=\"Save\"i]")`.

## Architecture and flow

```
traceforge generate <session-dir>
  FileStore::load            the only read path; a quarantined session is refused here
  tf_codegen::generate       pure: Session in, files and report out
    validate                 structure, schema version, engine version, attribution present
    step_blockers            from tf-analyze, before anything is generated
    replay_blockers          from tf-analyze
    pass 1                   number the steps (actions and flagged unrecorded interactions)
    pass 2                   fixtures, in recorded order
    pass 3                   test body, in recorded order
    self_check               every blocker is in the report and stops the test; else nothing is generated
  write files                into an empty directory or one TraceForge wrote before
```

Reused, not reimplemented: `tf_store::Session`, `SessionStore::load`, `Session::is_recovered`, `end_reason`, `tf_analyze::step_blockers`, `replay_blockers`, `is_api`, `Action::locator()`, `Attribution::assertable_action()`, `needs_review()`.

## Generated actions

| Recorded | Generated |
|---|---|
| Click | `.click()` |
| Fill | `.fill("value")`; a secret field: `.fill(process.env.TF_SECRET_STEP_n ?? "tf-redacted")`, noted in the report |
| Select | `.selectOption("value")` |
| Check / Uncheck | `.check()` / `.uncheck()` |
| Press Enter | `.press("Enter")` |
| Link navigation | the click, then `page.waitForURL(...)` for the URL the recording shows the page reached |

An action becomes a step only through `Action::locator()`: a verified resolution and a locator that matched exactly its target. Anything else becomes a step that throws.

## Network fixtures

- One entry per fetch/XHR exchange, in recorded order: method, URL, request headers and body, response status, headers and body, the attribution exactly as stored, and the step it belongs to.
- **Matching:** method, URL and body must be equal. Two exceptions: a redaction placeholder matches anything, and JSON bodies are compared by content (the recorder stores them with sorted keys).
- **Repeated calls:** the same call made again gets the next recorded answer; the last repeats.
- **Waiting:** a step waits only for calls attributed to it with assertable confidence (0.8). Ambiguous, low-confidence and unattributed calls are still answered, are waited on by no step, and are listed under `attribution_review`.
- **No response in the recording** (failed or cancelled): the call is failed on replay, as it was.
- **Response not recorded** (timeout, too large, streaming, download, binary, redirect): the entry has no response and a reason. On replay the call fails and the test fails with that reason. Nothing is invented.
- **Unknown call:** failed and listed. Other origins are never contacted.
- Uses `page.route`. No mock server.

## How `step_blockers` is enforced

1. Called before generation; its result decides which steps are executable.
2. Each reported record becomes `notGenerated(<record>, "<reason>")` at its place in the test, and an entry in `blocked_actions` or `unsupported_interactions`.
3. `self_check` runs on every generation: every blocker in the report, every recorded action accounted for exactly once, one throwing step per blocked record. If it fails, the status is `blocked` and no project is written.
4. Test `no_blocker_is_ever_silently_ignored`: 64 sessions covering every combination of six kinds of trouble; 192 blockers checked against the report, the spec and the fixtures.

Blocked by the generator in addition to what analysis reports: an action inside a frame, a key other than Enter, a fill or select with no recorded value, a locator that quotes a redacted value.

## Status

| Status | Meaning | Exit code |
|---|---|---|
| `complete` | Every action is a step, every API call has its recorded answer | 0 |
| `incomplete` | Project written; something recorded is not in it, and the test fails there | 3 |
| `untrusted` | From a recovered session, with `--allow-recovered`. `coverage` says complete or incomplete | 3 |
| `blocked` | Only the report is written | 1 |

Makes a result incomplete: a blocked action, an unsupported interaction, an unavailable or missing response, a WebSocket, a cross-origin frame, a renderer crash, a recording that did not end normally.

**Recovered sessions:** blocked by default, with the reason and the flag named. With the flag the status is `untrusted`, the spec carries `trust: "recovered"`, and a recovered session is always `incomplete` (it ended as interrupted). An unrecovered (quarantined) session never reaches the generator: the store refuses it.

`traceforge-report.json` lists: generated actions, blocked actions, unsupported interactions, locator problems, fixtures, missing fixtures, unavailable response bodies, attribution review, warnings, session trust and end reason, `replay_verified: false`.

## Tests

`cargo test -p tf-codegen`: 19 passed. `cargo test -p tf-cli --test generate`: 2 passed. `cargo test --workspace`: 175 passed, 0 failed.

| # | Required case | Test |
|---|---|---|
| 1 | Simple complete session | `t01_simple_complete_session` |
| 2 | Actions in original order | `t02_every_action_kind_in_recorded_order` |
| 3 | Duplicate labels | `t03_duplicate_labels_use_each_actions_own_verified_locator` |
| 4 | Unresolved action | `t04_unresolved_action_stops_the_test_where_it_happened` |
| 5 | Multiple blockers | `t05_several_blockers_are_all_reported_and_all_in_the_test` |
| 6 | Unsupported interaction | `t06_unsupported_interaction_is_a_failing_step_not_a_gap` |
| 7 | Wrong or ambiguous attribution | `t07_a_step_waits_only_for_requests_the_recording_gives_it_with_confidence` |
| 8 | Several requests to one endpoint | `t08_repeated_requests_to_one_endpoint_get_their_own_answers_in_order` |
| 9 | Repeated responses and ordering | `t08`, `t09_matching_is_exact_except_where_the_recording_was_redacted` |
| 10 | Unavailable body | `t10_unavailable_response_body_is_never_replaced_by_an_invented_one` |
| 11 | Recovered session | `t11_...`, `quarantined_and_recovered_sessions_through_the_binary` |
| 12 | No network | `t12_session_with_no_network_traffic` |
| 13 | No interactions | `t13_session_with_no_user_interactions` |
| 14 | Deterministic | `t14_same_session_same_bytes`, and regenerated through the binary |
| 15 | Verified without a usable locator | `t15_verified_action_without_a_usable_locator_is_blocked` |

Also: `no_blocker_is_ever_silently_ignored`, `hostile_recorded_text_stays_inside_string_literals`, `a_session_that_is_not_well_formed_generates_nothing`, `large_session_is_generated_quickly`, `generate_from_a_real_recording`.

How the files themselves are checked:

- **Playwright's loader** (`playwright test --list`, version 1.65.1) compiles the spec, helper and config of 13 generated projects (12 built sessions, 1 real recording) and lists one test in each. No browser starts.
- **The generated route helper** is run in Node on its generated fixtures with a stand-in page (`drive-routes.mjs`): this is where matching, ordering and refusal are asserted.
- **Not done:** a TypeScript type check (`tsc` is not installed in the repo; the loader checks syntax, not types).

Two test expectations were wrong when first written and were corrected, not relaxed: a check that the spec never contains the word "verified" (it says `replayVerified: false`), and an expectation that the real recording would be `complete` (it contains a flagged cross-origin frame, so `incomplete` is right).

## Generated project

```
playwright/
  flow.spec.ts
  flow.fixtures.json
  traceforge-routes.ts        64 lines, no dependency
  playwright.config.ts        baseURL = TF_BASE or the recorded origin
  package.json                @playwright/test pinned to the version whose engine checked the locators
  traceforge-report.json
```

From the real recording of the test app (`generate_from_a_real_recording`), unedited:

```ts
test('recorded flow', async ({ page, baseURL }) => {
  const tf = await install(page, fixtures, new URL(baseURL!).origin);
  await page.goto("/");
  await test.step("1 fill getByRole('textbox', { name: 'Username' })", async () => {
    await page.locator("internal:role=textbox[name=\"Username\"i]").fill("demo");
  });
  await test.step("2 fill getByRole('textbox', { name: 'Password' })", async () => {
    await page.locator("internal:role=textbox[name=\"Password\"i]").fill(process.env.TF_SECRET_STEP_2 ?? "tf-redacted");
  });
  await test.step("3 click getByTestId('signin')", async () => {
    await Promise.all([
      tf.served(1),
      page.locator("internal:testid=[data-testid=\"signin\"s]").click(),
    ]);
  });
  await test.step("4 click getByTestId('load')", async () => {
    await Promise.all([
      tf.served(2),
      page.locator("internal:testid=[data-testid=\"load\"s]").click(),
    ]);
  });
  await test.step("5 click getByRole('link', { name: 'Go to page' })", async () => {
    await page.locator("internal:role=link[name=\"Go to page\"i]").click();
  });
  await page.waitForURL(u => u.pathname + u.search === "/page2.html");
  await test.step("6 click getByTestId('echo')", async () => {
    await Promise.all([
      tf.served(3),
      page.locator("internal:testid=[data-testid=\"echo\"s]").click(),
    ]);
  });
  expect(tf.problems).toEqual([]);
});
```

A blocked step looks like this:

```ts
  await test.step("2 NOT GENERATED click", async () => {
    notGenerated(4, "Click has no verified locator: the page changed before the target could be verified");
  });
```

## Performance

| Case | Time |
|---|---|
| 500 actions, 5,000 exchanges, 14.4 MB of output | 18 ms release, 250 ms debug |
| Real recorded session through the binary, including load and write | 18 ms |

## Known limitations

1. **This real recording will probably fail on replay.** Its second call is `GET /api/items?cause=load&_=1794769285829`: a cache-busting timestamp. Matching is exact, so replay will report "no recorded answer". It fails loudly, not silently, but it fails. This is the templating and volatile-field work that was not built.
2. Request header values are stored in the fixtures but not matched.
3. A secret typed into a field is replaced by a stand-in; a page that validates the value client-side will behave differently.
4. A recorded value that was redacted in part is typed as the placeholder text.
5. Redirects answered to fetch/XHR are not replayed (reported as missing fixtures).
6. Resources from other origins (CDN scripts, fonts) are blocked on replay; a page that needs them will break. Listed as a warning.
7. The internal selector syntax is specific to the Playwright version; `package.json` pins it.
8. No assertions are generated beyond "every call was answered from the recording". Assertions are not recorded yet.
9. The clock is not frozen and there is no live mode.
10. The hostile-text check uses 9 strings, not the 200 of A10.

## Outstanding for Day 4

1. Run the generated tests. Nothing here says they pass.
2. Volatile request parts (limitation 1) are the first thing replay will hit. Decide from evidence: mark volatile query and body fields as wildcards, freeze the clock, or both.
3. Confirm in a real browser: `internal:` selectors through `page.locator`, `set-cookie` with several values, fulfilment of cross-origin calls, `waitForURL` after a link click.
4. A13: ten consecutive idle runs still not done.
5. Reference applications: every figure is still from the spike test app and built sessions.

## Reproduce

```
cargo test -p tf-codegen
cargo test -p tf-cli --test generate -- --nocapture
cargo test --workspace
traceforge generate <session-dir> [--out <dir>] [--allow-recovered]
```
