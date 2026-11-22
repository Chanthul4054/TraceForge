# Windows replay process safety: a job object per replay

Status: **implemented and tested on Windows 11 Pro 10.0.26300, 2026-11-19.** This replaces `taskkill /PID <node> /T /F` in `traceforge verify` (approved by the project owner, brief of 2026-11-18). It answers DAY6.md section 5, which stays as it was written. The code is in `crates/tf-verify/src/job.rs`, its use in `execute()` in `crates/tf-verify/src/lib.rs`, and the tests in `crates/tf-verify/tests/job.rs` and `crates/tf-cli/tests/replay.rs`.

## 1. Before: the lifecycle and the stale-parent risk

| Step | What happened (up to `8316d6b`) |
|---|---|
| Start | `Command::new("node").spawn()`. node runs at once, in the CLI's kill-on-close job (`tf_capture::browser::kill_children_on_exit`, `main.rs`), like everything `traceforge` starts |
| Normal end | Playwright closes its browser and node exits; `verify` waits for node |
| Time-out | `taskkill /PID <node> /T /F`, its result not checked, then `kill` on node, then wait for node |
| `traceforge` killed | the CLI's job ends everything in it |

`taskkill /T` finds a process's "children" by the parent process id each process records. That id is a number, not a reference. It stays after the parent has ended, and Windows reuses ids. A process that names an id as its parent need not have been started by the process that now has that id. DAY6.md measured the exposure: 16 processes on this machine named a parent id that had ended or belonged to a later process.

The test below adds direct evidence of the risk (the Test F control, section 6). `taskkill /T` on a dummy process force-ended a second process, which the dummy had not started but which named the dummy as its parent. Whether `taskkill /T` would also end an *older* process that names a reused id (does it compare creation times?) is still unknown. The new design does not depend on the answer.

## 2. After: the architecture

```
traceforge  (outer job: kill-on-close; unchanged)
└── replay job  (one per verify run: kill-on-close, no breakaway, unnamed, not inheritable)
    └── node: the Playwright runner, in the job before it runs
        ├── node's own job (libuv creates it; nested inside the replay job)
        │   └── Playwright worker, Chrome and Chrome's children
        └── anything else they start: created inside the job, cannot leave it
```

Every process of the replay is in the replay job, and nothing else is. Stopping a replay means ending its job. No process is ever found by its parent id, and no process is ended by id.

### Win32 APIs used

| API | Use |
|---|---|
| `CreateJobObjectW(NULL, NULL)` | the replay job: no security attributes (the handle is not inheritable), no name (no other process can open it by name) |
| `SetInformationJobObject(JobObjectExtendedLimitInformation)` | `LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, nothing else |
| `CreateProcessW` with `CREATE_SUSPENDED` | through `std::process::Command` and `CommandExt::creation_flags` |
| `AssignProcessToJobObject`, `IsProcessInJob` | assign, then check by handle |
| `PssCaptureSnapshot(PSS_CAPTURE_THREADS)`, `PssWalkMarkerCreate`, `PssWalkSnapshot(PSS_WALK_THREADS)`, `PssWalkMarkerFree`, `PssFreeSnapshot` | find the one thread of the suspended runner (see below) |
| `OpenThread`, `GetProcessIdOfThread`, `ResumeThread` | open that thread, check that it is the runner's, resume it |
| `QueryInformationJobObject` | `JobObjectBasicAccountingInformation` (active processes), `JobObjectBasicProcessIdList` (members), `JobObjectExtendedLimitInformation` (limits, for the tests) |
| `TerminateJobObject` | ends every process in the job and in jobs nested in it, exit code `0xDEAD` |
| `OpenProcess(SYNCHRONIZE \| PROCESS_QUERY_LIMITED_INFORMATION)`, `WaitForSingleObject` | wait for each member to finish exiting |

The runner's thread is looked up because the standard library does not hand out the thread handle that `CreateProcessW` returned (`ChildExt::main_thread_handle` is unstable on Rust 1.99.1). A first version used a system-wide Toolhelp thread snapshot, which took **81 ms** per replay (measured, section 7). The snapshot is now of the runner process alone, through the process handle `Child` holds. That handle also keeps the runner's id from being reused while it is held. The lookup takes **0.2 ms**. No new crate is used: `windows-sys` 0.59 was already in the lock file, and only features are added.

Handles are owned. The job is an `OwnedHandle` (`Job`). The thread handle, each member's handle, the snapshot and the walk marker are `OwnedHandle`s or small structs that free them on drop. Every `unsafe` block has a `SAFETY` comment.

## 3. Starting a replay

`job::start_in(&job, &mut command)`:

1. `Job::new()`: create the job and set its limits. A failure here means no process is started.
2. Create node suspended. It now exists in the CLI's outer job (it inherits that job) and has run no instruction of its own.
3. `AssignProcessToJobObject(job, node)`.
4. `IsProcessInJob(node, job)` must say yes.
5. Find node's one thread. There must be exactly one, and it must belong to node.
6. `ResumeThread` must return 1, meaning it was suspended exactly once and is now running.

Failure handling:

- **3 or 4 fails:** node is terminated (`TerminateProcess`, then waited for) without ever having run. The error reads "...; the process was never resumed and has been terminated".
- **5 or 6 fails, with node already in the job:** the job is ended, node is terminated, and the error reads "...; the process has been terminated with its job".
- **Return value 0 from `ResumeThread`** means something else resumed node first. That is reported as a failure, not accepted.

`verify` turns any of these into an error, "node could not be started inside the replay's own job object: ...", and a `blocked` result. **It never falls back to starting node outside the job, and never to `taskkill`.**

## 4. Stopping a replay

| Case | What `verify` does |
|---|---|
| Time-out | `job.stop(10 s)` (below), then read the logs. The report says "the whole replay did not finish within N s; its job object was ended, and none of its processes was left M ms later", and `timing_ms.stop` = M |
| Normal end: node exited | wait at most 2 s for the job to count no process. If something is still running, it is stopped the same way, and a warning gives the count |
| Stop not confirmed | a **failure** in the report: "the replay's processes could not be confirmed stopped ...", with the job's count and the ids that had not exited |
| Always, last | the job handle is closed: kill-on-close ends whatever might still be in it |

`Job::stop`:

1. List the members and open each one by id. Keep it only if `IsProcessInJob` confirms, by its handle, that it is in this job. An id reused by an unrelated process is never kept. Even then it would only have been waited for, never ended.
2. `TerminateJobObject`.
3. Wait until the job counts no process.
4. Wait for every member's handle to be signaled.
5. Success only if both waits finish within the limit. Otherwise return an explicit failure with the job's count and the ids still running.

Step 4 is needed because of a measured fact. Right after `TerminateJobObject` returns (about 0.3 ms), the job counts **0 active processes**, and its member list is empty. The processes' own handles are signaled only about **10 to 12 ms later**. So the count says the processes were told to end, not that they have finished exiting. Only a handle wait says the latter.

## 5. Nested jobs and the outer job

Microsoft's rules, in brief: since Windows 8 a process can be in several jobs if they form a hierarchy. A process already in a job can be assigned to a new job only if that job is empty or already in its hierarchy, and only if the new job has no UI limits. Ending a job ends the processes of its nested jobs. Breakaway is decided up the chain: a child process leaves its own job and the jobs above it only as far as the first job that does not allow breakaway. ([Nested jobs](https://learn.microsoft.com/windows/win32/procthread/nested-jobs), [AssignProcessToJobObject](https://learn.microsoft.com/windows/win32/api/jobapi2/nf-jobapi2-assignprocesstojobobject).)

What that means here, and what was measured:

- **The replay job nests inside the outer job.** node, created suspended, is already in the outer job. The replay job is empty when node is assigned, and it has no UI limits, so the assignment nests it. The outer job is unchanged. `traceforge` still joins it before it starts anything.
- **node puts its own children in a job of its own.** libuv creates a job with `BREAKAWAY_OK | SILENT_BREAKAWAY_OK | KILL_ON_JOB_CLOSE` and assigns each child to it. That job nests inside the replay job.
  - Its children's children *silently break away* from libuv's job. By the rule above they stop at the replay job, which allows no breakaway.
  - Measured: every level of a three-level node tree, and node with Chrome and all 8 of Chrome's processes, are in the replay job.
- **Breakaway inside libuv's job:** a child of node that asks for `CREATE_BREAKAWAY_FROM_JOB` is started, because libuv's job allows it. It leaves libuv's job only, and is still in the replay job (measured).
- **Breakaway directly in the replay job:** refused, error 5 (measured).
- **If `traceforge` dies** at any point, the outer job ends everything. That includes a runner that is still suspended and not yet in a replay job (Test C).

**Where nesting is not possible**, the assignment fails and the replay is `blocked` with the error. Examples: Windows 7, or `traceforge` itself running in a job that cannot have a job nested under it. Nothing runs outside a job in that case. That path was exercised only with a job handle lacking the assign right (Test G). No machine with an incompatible enclosing job was tried.

## 6. Tests

`cargo test -p tf-verify --test job` runs the tests one at a time (they share a lock). Each starts real processes and checks real job membership.

| Test | What it does | Result |
|---|---|---|
| Job configuration | limit flags are exactly `KILL_ON_JOB_CLOSE`, with no `BREAKAWAY_OK` and no `SILENT_BREAKAWAY_OK`; the handle is not inheritable | passed |
| **A** normal end | CLI teardown test: a replay ends by itself | 10 to 13 processes seen, **0 left** 500 ms after (3 of 3 runs) |
| **B** time-out | CLI teardown test: a stuck replay hits the limit | job ended, no process left after **89 to 96 ms**, reported as such (3 of 3); the tree and repeated-run tests below: ended in 9 to 11 ms |
| **C** `traceforge` killed | CLI: `traceforge` killed from outside with 10 replay processes; module: a helper holding the outer job, a replay job with a three-level tree, and a suspended runner not yet assigned, is killed | **0 left** (3 of 3); module: all gone within 12 to 13 ms, and the suspended runner never ran (its marker file was never written) |
| Closing the job | a three-level tree in a job whose only handle is closed without the job being ended (property 6 alone; in C the outer job closes as well) | all three gone within 9 to 13 ms (3 of 3) |
| **D** containment | a three-level node tree; real Playwright with Chrome | all three levels in the job and ended with it; Playwright: the job held node and 8 `chrome.exe`, none of their children outside it, all ended |
| **E** breakaway | `CREATE_BREAKAWAY_FROM_JOB` from a process in the replay job, and from a child of node (inside libuv's job) | refused with error 5; inside libuv's job: started, **still in the replay job**, ended with it |
| **F** stale or spoofed parent | see below | the unrelated process is **not in the job and survives** both the job being ended and the job being closed |
| **G** assignment fails | 20 runners given a job handle without the assign right; one runner whose thread was suspended twice | "AssignProcessToJobObject failed: Access is denied. (os error 5); the process was never resumed and has been terminated"; never ran (no marker file); no runner left; handles 89 → 90 over 20 runners (not one per runner). Resume: "suspended 2 times, not once: it is still suspended; the process has been terminated with its job"; never ran |
| **H** repeated runs | 20 replays in one job test (10 end by themselves, 10 are stopped); `cargo test -p tf-verify` 6 times (once with `--test-threads=1`); the CLI teardown test 3 times; the lifecycle measurement (15 replays) twice | every run passed; stops median 9 ms, max 10 ms; handles 89 → 89 over 20 runs, 167 → 167 → 167 over 15 replays; no unrelated process ended |

### The stale-parent test (F)

Windows did not reuse an id in 1,000 attempts (DAY6.md). So the test does not wait for reuse. It creates the situation reuse would cause directly: an unrelated process whose recorded parent id is a replay process's id.

1. Create the replay process (`PING.EXE`) suspended, with `spawn_suspended`.
2. Create an unrelated process (`PING.EXE`) with `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` set to the replay process's handle. Its parent id is now the replay process's id, which the test checks. It was created after the replay process, so even a creation-time check would accept it as a child. The order matters: a process created with an explicit parent inherits that parent's *jobs*. So it is created while the replay process is not yet in the replay job. It is then outside the replay job, exactly like an unrelated older process that names a reused id.
3. `contain` the replay process in the job.
4. Check: the replay process is in the job, the unrelated one is not, and the job's member list is exactly the replay process.
5. `job.stop`: the replay process ended with exit code `0xDEAD`. The unrelated process is still running 1 s later, and 500 ms after the job handle is closed.
6. **Control:** the same pair, a dummy and a process naming it as parent, ended with `taskkill /PID <dummy> /T /F`. This runs only if nothing else on the machine names the dummy's id as parent. Result: `taskkill` ended the dummy *and* the process that merely named it as parent (and that process's console host).

So the old mechanism ends an unrelated process that names the target's id as parent; the new one does not. The control does not settle whether `taskkill /T` checks creation times. It no longer matters: nothing in the replay path uses parent ids.

### What else was investigated

| Question | Finding |
|---|---|
| Handle inheritance | the job handle is not inheritable (tested), so no replay process holds it. Otherwise inheritance is as before: `std::process::Command` passes node its three standard handles (null and two log files), and any handle `traceforge` holds marked inheritable (the standard library creates none) |
| Process and thread handle ownership | `Child` owns node's process and initial thread handles. `first_thread` opens a second thread handle, closed right after resuming. The job's handle is owned by `Job`, never duplicated, closed on drop |
| Start-up race | none: node runs nothing before it is in the job, so it starts nothing before |
| `traceforge` exits during creation | before assignment, node is suspended in the outer job, and ends with it (Test C covers this case) |
| Resume fails after assignment | the job is ended and node terminated; never ran (Test G) |
| A process exits between assignment and the time-out | it is not in the member list, or its id now names a process outside the job, which `IsProcessInJob` filters out. It is never ended by id in any case |
| Can the active count be trusted? | it says "told to end", not "has exited": 0 about 10 ms before the handles are signaled. So `stop` also waits on handles |

## 7. Performance

All measured on this machine with Chrome 158 and Playwright 1.65.1. Lifecycle figures come from `cargo test -p tf-cli --test replay replay_process_lifecycle_cost -- --ignored --nocapture`, run alone, two invocations each: 10 normal and 5 stopped replays through `tf_verify::verify` in one process.

| | Before (`taskkill`, `8316d6b`) | Job, Toolhelp lookup (not committed) | **Job, process snapshot (committed)** |
|---|---|---|---|
| Start-up, median of 10 | 2191 / 2198 ms | 2305 / 2304 ms | **2199 / 2180 ms** |
| Shutdown after a normal end | 335 / 354 ms | 344 / 350 ms | **346 / 372 ms** |
| Time limit to `verify` returning | 364 / 363 ms | 274 / 259 ms | **148 / 159 ms** |
| Handles of the calling process | flat (177, 171) | flat (171) | **flat (167)** |
| Private memory | 4 to 5 MB | 4 MB | **4 MB** |
| Replay processes left | 0 | 0 | **0** |

The finer split is from a probe, temporary and not committed, of six runs each:

- **`node -e 0` to exit:** plain spawn 74 to 76 ms. In a job: 159 ms with the Toolhelp lookup (of which `start_in` 89 ms, the lookup alone 81 ms), and 74 ms with the process snapshot (`start_in` 6.8 ms, the lookup 0.2 ms).
- **Browser launch:** the same inside and outside the job (median 335 against 335 ms).

The stop-time difference between the two job columns does not come from the lookup, which is not on that path. It is run-to-run variation. Both are faster than `taskkill`.

## 8. Limits and remaining concerns

- **Windows 8 or later only.** Tested only on Windows 11 (the MVP's target). Where the replay job cannot be nested, the replay is `blocked` (section 5); this was not tried on such a machine.
- **Processes started for the replay by something outside it** are not in the job: a service, Task Scheduler, WMI `Win32_Process.Create`, an out-of-process COM server. No job-based design contains these. `taskkill /T` did not reach them either. Playwright and Chrome were not seen to do this (Test D found no member's child outside the job).
- **A caller of the library without the outer job.** If that caller is killed between creating node and assigning it, a suspended node is left behind. It never runs, but stays until reboot or until someone ends it. `traceforge` always joins the outer job first. `tf_verify::verify` called from other code does not.
- **A process created between the member list and `TerminateJobObject`.** It is ended (it is in the job), but `stop` confirms it only through the job's count, not its handle. The same applies to a member whose handle could not be opened. Its last ~10 ms of exit are not awaited.
- **A normal end** reads the logs once node has exited and the job counts no process. A process the job no longer counts may still be finishing its exit for ~10 ms. node and its Playwright worker, which write the logs, have exited by then (node waits for its worker). This was not separately proven.
- **More than 1,024 processes in one replay** makes the member list fail. `stop` still ends the job, then reports the stop as not confirmed: it fails closed.
- **A process with the user's own rights** could open the suspended runner and resume it before `contain` does. `ResumeThread` returning 0 detects that, unless the runner was then suspended again. Such a process could do worse things anyway: this is outside the threat model.
- **Not tested:** a Node child started with `detached: true`. It is still created inside the job, since libuv does not ask for breakaway. Also untested: very slow machines where Chrome takes more than 10 s to exit after the job is ended. That case is reported as a failure, not hidden.
