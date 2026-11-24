# Reference flow T1: the todo app

Harness for flow T1 of `docs/proposals/reference-flows.md` (a draft), run by `reference_flow_t1` in `../replay.rs`. It is opt-in: the test is ignored unless asked for, and needs the app checked out outside Git.

Nothing it creates enters Git: the upstream app, its dependencies, the database, the recording, the generated project and the logs. The app goes wherever you put it; everything else goes in a fresh `%TEMP%\tf-tests\reference-t1-<pid>` directory.

## Setup, once

Needs git, Node 24 and Chrome. Clone into any directory outside the repository:

```
git clone https://github.com/docker/getting-started-app <dir>
git -C <dir> checkout --detach 6b025fc53bc7b9bef435d6b09bcd1da5a871c9cc
npm ci --prefix <dir>
```

The test uses Playwright from `spikes/replay/node_modules`, as the other replay tests do, and records the version it ran.

The app has no LICENSE file (its `package.json` declares MIT): see the proposal's decision D1.

## Run

Alone, with port 3000 free:

```
TF_REFERENCE_TODO=<dir> cargo test -p tf-cli --test replay reference_flow_t1 -- --ignored --nocapture
```

In PowerShell, set `$env:TF_REFERENCE_TODO = '<dir>'` first.

## Files

| File | Role |
|---|---|
| `expected-t1.json` | The expectations frozen from the live run of 2026-11-24. **Do not edit it.** The test checks its SHA-256, `815c05e8617610425f6067ca5c3f657c431971069a825f14802a37555ce4c1a5` |
| `seed.mjs` | Reset: recreates the app's table and the two seeded rows (`node:sqlite`; the app must be stopped) |
| `outcome.js` | Read-only page probe. It reports an item's state apart from its toggle's next action |
| `observer.cjs` | Validation-only observer, loaded with `NODE_OPTIONS=--require`. It reads the replay page before Playwright closes it, and writes its own failures as records |
| `check.cjs` | Validation. It needs exactly one outcome record of this run and of the expected page, no observer error and no record of another run; then the frozen outcome. It fails even when Playwright passed |
| `manifest.cjs` | SHA-256 of a file, or of every file in a directory |
