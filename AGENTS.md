# Fcitx5 for Windows Next — Agent Rules

An open-source Windows input method: one TSF entry in front of the real Fcitx5 Core, with a Rust
candidate window, Settings, launcher and package manager. The product goals, in priority order:

1. **Typing never breaks.** A key is never lost, delayed noticeably, or swallowed.
2. **Small.** Little memory, no idle CPU, small download.
3. **Fast.** Every key answers within a frame; windows open instantly.
4. **Beautiful and simple.** Few settings, plain words, native look, consistent in light and dark.
5. **Safe.** No keystroke leaves the input path; everything downloaded is verified.

Every change is judged against these five, in this order. A change that helps one by hurting an
earlier one is wrong.

## Sources of truth

1. `docs/product-contract.md` — long-lived invariants. Never weaken them in passing.
2. `docs/requirements.md` — what the product must do, what is cut, and the prioritized backlog.
3. This file — how to work.

`docs/tasks/`, `docs/audits/` and other dated documents are history. They describe files and
architecture that may be gone; read them only when a task points at them.

## Engineering standards

These are requirements, not advice. A pull request that breaks one needs a comment in the code
saying why, or it is not ready.

**Typing comes first.** Being able to type, in the input method the user chose, ranks above every
other standard here: speed, power, memory, size. An optimization that can change how an input
method or a scheme's scripts run (the Lua runtime, librime, an addon's loading) is not ready until
it has run in a scheme this project does not ship, with that scheme's own scripts, through typing,
every menu entry, deploying and an engine restart (`engine_e2e --scheme-walk`). When such a change
and a saving cannot both be had, the saving goes.

### Complexity and bounds

- The key path (TSF callback → IPC → engine → candidate frame → paint) is O(candidates shown), with
  the candidate count capped by the protocol. Nothing on it may scale with dictionary size, history
  length, installed plugins, or the number of open applications.
- Every collection that outside input can grow has a stated cap: frames, strings, candidate lists,
  context maps, caches, queues, file reads, downloads, archive entries. Reject or truncate at the
  cap; never allocate first and check later.
- No quadratic passes over lists that can pass a few dozen items (plugin catalogs, scheme lists,
  option trees, file inventories). Use a map or sort once.
- Prefer one pass and borrowed data. Do not collect into a `Vec` or clone a `String` to iterate once.

### Performance

- No allocation, formatting, environment lookup, file access or system call on the key path that
  does not serve this key. Diagnostics cost nothing when they are off: check the switch before
  building the message.
- Reuse buffers that live as long as their owner instead of allocating a frame-sized buffer per
  request.
- Nothing blocks a host application's UI thread without a deadline. Deadlines are short on the key
  path (`INPUT_DEADLINE_MILLISECONDS`) and the answer to a missed one is to pass the key through.
- Resident processes (launcher, engine, candidate window) sleep in the kernel on handles and
  events. No polling timers; a periodic wake-up needs a reason written next to it and an interval
  of seconds, not milliseconds.
- Work that is not needed to type the first character is done lazily or off the start-up path.
- Measure before and after when a change claims a speed or memory win:
  `tools/measure-footprint.ps1` (memory, threads, handles, idle CPU and context switches of the
  resident processes) and `tools/benchmark.ps1` (codec and key round trip).

### Power (CPU and GPU)

An input method runs all day in every application, so its idle cost is paid on every laptop
battery. Idle means zero: no CPU time, no wake-ups, no GPU work.

- A resident process with nothing to do is blocked in the kernel on handles. Target wake-ups per
  second while idle: launcher 0, candidate window 0, engine below 1.
  `tools/measure-footprint.ps1` reports them and the Preview Package workflow runs it.
- A timer exists only while the thing it serves is visible or pending, and is killed when that
  ends. Timers that tolerate delay are coalescable and say how much delay they tolerate.
- Watch for change with notifications (events, `ReadDirectoryChangesW`, registry notifications,
  process handles), not by re-reading state on a schedule.
- The candidate window paints only when its content, position or theme changed, and only the
  window it owns. No animation loop, no per-frame redraw, no continuous composition, no layered
  effects that keep the compositor busy while nothing moves. A hidden window holds no timers and
  does no painting.
- Rendering is the software path sized to the window. Do not create a GPU device, swap chain or
  hardware-accelerated surface for the candidate window or Settings; a discrete GPU must never be
  woken by typing.
- Background work that is not typing (update checks, repository refresh, dictionary deployment,
  cleanup) runs at low priority, is batched, backs off, and waits when the machine is on battery
  saver or in a full-screen application. It never runs because a key was pressed.
- Never keep the display or the system awake, and never spin while waiting: no busy loops, no
  `Sleep(0)`, no retry without a growing delay.
- Per key, do the work once: one IPC round trip, one layout, one paint. Do not measure text twice
  or repaint a frame that did not change.

### Memory

- A resident process holds only what typing needs. Budgets (idle, private bytes): engine 55 MiB,
  launcher 2 MiB, candidate window 3 MiB; the TSF DLL adds well under 1 MiB to each host. A change
  that raises one states the cost and the reason.
- Load fonts, themes, images, dictionaries and optional addons when first used, and free what a
  closed window or a disabled feature used. Settings exits fully when closed.
- Buffers are sized to their content and capped; a cache has a size limit and an eviction rule.
  Large files (dictionaries, data packs) are memory-mapped or streamed, never read whole.
- No leaks across a long session: per-context state is removed when the context goes away, and
  maps keyed by window, thread or process are bounded.
- Few threads: a thread per client or per request is not acceptable. Idle threads are released.

### Network

- Typing never touches the network. No request is made from the TSF DLL, the engine's key path
  or the candidate window, and none carries anything the user typed.
- The product talks only to its release and plugin repository hosts, over HTTPS, through the
  downloader process. No telemetry, no analytics, no third-party endpoints.
- Background checks are rare and small: at most one update check a day, conditional requests,
  signed metadata first and payloads only when something changed. Updates fetch only the parts
  that differ (the data pack is skipped when its hash is unchanged).
- Downloads resume or restart cleanly, are size-capped before the first byte is written, and are
  verified before use. Failures back off; nothing retries in a loop.
- Respect metered connections and battery saver: defer everything that is not user-initiated.
- Offline is a normal state: every installed feature keeps working, and the UI says plainly what
  needs a connection.

### Disk

- Small install: features that are off by default ship as plugins or data packs, not in the
  installer. New dependencies need a reason and a size: prefer the standard library and the
  `windows` crate. No GUI runtime, web view, async runtime or heavy framework (see the contract's
  non-goals).
- No disk access per key. Configuration is read once and re-read on change; user dictionaries are
  written by their engine in batches, never on every commit.
- Idle means no writes: no periodic state files, heartbeats or log lines. Diagnostics are off by
  default, size-capped and rotated when on.
- Write only when content changed, atomically, and to the user's own data directory. Program
  files are read-only at run time.
- Clean up after yourself: temporary files, old runtime generations, superseded packages and
  download scratch are removed on success and on the next start after a failure. Uninstall
  removes everything the product created except user dictionaries the user chooses to keep.

### Security and privacy

- Keys, preedit, candidates, commits, surrounding text and dictionary contents never reach a log,
  trace, crash report, diagnostic file or network request. This includes virtual-key codes and
  text lengths that reveal content. Password and other sensitive input scopes bypass the engine.
- Everything read from outside the process is untrusted: IPC frames, config and theme files,
  plugin archives, repository indexes, downloaded schemes. Parse with explicit size limits, validate
  before use, fail closed.
- IPC peers are verified (user, session, executable path) before the first byte is trusted. Pipes
  carry an explicit ACL.
- Downloads are HTTPS to an allowlisted host, size-capped, hash- or signature-checked before
  anything is extracted, and extracted without following `..`, absolute paths or links.
- Child processes get an absolute path, an argument vector (never a shell string), a job object and
  a timeout.
- No `unsafe` unless a Win32/COM/C boundary requires it. Pure Rust files carry
  `#![forbid(unsafe_code)]`; FFI files carry `#![deny(unsafe_op_in_unsafe_fn)]`, keep `unsafe`
  blocks narrow, and say why each is sound in a `SAFETY` comment.
  `rust/measurement-core/tests/rust_safety_policy.rs` enforces this list.
- No panics across FFI or into a host: COM callbacks and window procedures run inside
  `catch_unwind`. Inside the engine path prefer `Option`/`Result` to `unwrap`/`expect`/indexing.
- No hooks, input injection, UI Automation of other apps, or process-memory access, ever.

### Reliability

- The TSF DLL fails open: if the engine is slow, gone or wrong, the key goes to the application.
- Retries back off and stop (circuit breaker). Nothing restarts or retries in a tight loop.
- A fallback says that it is one, and ends by itself. Safe Mode shows in the indicator, and the
  launcher tries a normal start again after a while; the user never has to sign out to get their
  input method back.
- Files are written atomically (temporary file, flush, rename). A crash at any point leaves either
  the old or the new file.
- State that two processes share has one owner; the others ask it.

### Code style

Follow the published guides below. Where two disagree, the earlier entry in each list wins, and a
tool configuration checked into this repository wins over any prose.

Rust:

- The Rust Style Guide as `rustfmt` applies it with default settings (`cargo fmt`), and Clippy with
  `-D warnings` (`clippy.toml`).
- The Rust API Guidelines: naming (`as_`/`to_`/`into_`, no `get_` prefix), common traits on public
  types, errors that implement `std::error::Error`, no out-parameters, documented panics.
- Google's Rust guidance for mixed C++/Rust code bases: `unsafe` only at FFI seams with a `SAFETY`
  comment per block, safe wrappers around every foreign call, no `unwrap`/`expect` outside tests
  and start-up invariants, newtypes instead of bare integers for ids, handles and units.
- Errors are typed (`enum` or a struct with a stable code), not strings matched by callers.
- Modules stay small enough to read: split a file before it passes about a thousand lines.

C++ (only `src/engine` and the build glue):

- Google C++ Style Guide for language use: no exceptions across the adapter boundary, no RTTI
  tricks, `explicit` single-argument constructors, no non-trivial globals, `const` and references
  by default, ownership through `std::unique_ptr`, fixed-width integer types at the ABI, includes
  for what is used.
- C++ Core Guidelines for resource and lifetime rules: RAII for every handle, no owning raw
  pointers, no `new`/`delete`, `std::span`/`std::string_view` for non-owning views, no C casts.
- Formatting comes from `.clang-format` (LLVM base, four spaces, 100 columns) as applied by the
  pinned LLVM: `tools/check-cpp-format.ps1` checks it in CI and `-Fix` applies it. Naming follows
  the Fcitx5 code the adapter talks to.

Everywhere, from Google's engineering practices: small single-purpose changes, a description that
says why, comments that explain intent instead of restating code, tests in the same change, and
no dead code or commented-out code left behind.

## UI/UX standards

The Settings window and the candidate window are part of the product's quality bar, not decoration.

- **Simple first.** Each page shows what most people change. Rare options go behind one clearly
  named entry (Advanced, or a details row). When in doubt, remove the control.
- **Instant.** Every control applies and saves as it changes. No Apply/Save buttons, no restart
  prompts when a live reload can do it. Destructive actions offer undo instead of a confirmation
  dialog where possible.
- **Plain words.** Labels say what the user gets, in the user's language, without internal names
  (addon ids, config keys, error codes, English fallbacks in a localized UI). An error says what
  happened and what to do next; the technical detail goes after it, never instead of it.
- **One design system.** Sizes, spacing, radii and type come from `rust/config-app/src/design.rs`
  (4 px grid, short type scale); colors come from theme roles, never literals. Every page uses the
  same page title, card, section title and row components.
- **Light and dark are equals.** Every change is checked in both, and in high contrast.
- **Layout holds.** Text never clips or overlaps at 100–200 % scaling, at the minimum window size,
  or in the longest locale. Lists scroll; pages do not grow walls of identical rows.
- **Every locale.** A new string is added to all files in `locales/` (`tools/check-locales.ps1`
  enforces identical keys). Do not build sentences by concatenation.
- **Keyboard and screen reader.** Controls are reachable by Tab, show focus, and carry a name.
- **The candidate window stays still.** Its position, label slots and text origins do not jump
  between keys; it never steals focus; it follows the caret's monitor and DPI.
- **Look at it.** A UI change is not done until its screenshots have been looked at: the
  `Settings Screenshots` workflow captures every page in light and dark from the pull request's
  build (branch `screenshots/settings`), and `README Screenshots` captures the candidate window.

## Architecture

- The only durable C++ is the direct Fcitx5 adapter in `src/engine` (`fcitx::Instance`,
  `InputContext`, addon/config objects, `InputPanel`, `CandidateList`). Everything else that is
  product-owned is Rust: TSF, candidate model/layout/paint, Settings, launcher, control, packages,
  updates, protocol.
- The TSF DLL loads no addons, no network code and no GUI; it talks to the engine over a bounded
  pipe protocol (`rust/protocol-core`).
- Settings, packages, updates and downloads live outside the key path and never see live input.
- One protocol version at a time. Do not keep old and new paths side by side.
- Do not add `#[no_mangle]` exports nobody calls; Rust calls Rust through normal functions.

## Working rules

- Read the code before trusting a document or an old audit finding.
- Make the smallest change that fully solves the problem, then stop. No drive-by renames,
  dependency churn or framework moves in the same pull request.
- A bug fix comes with a test that fails without it. Prefer deterministic fixtures and fake clocks
  to sleeps.
- Tests are Rust unless they exercise the C++ Fcitx adapter directly. Behavior the unit tests
  cannot reach goes into the real-engine acceptance (`rust/ipc-client/src/bin/engine_e2e.rs`, run
  by the Preview Package workflow) so CI proves it; do not hand the owner a manual test list.
- Run `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` before
  pushing Rust; Core CI fails on either.
- Search with `rg` and read ranges; do not load large files, `third_party/` or history wholesale.
- After two failed attempts at the same fix, stop and re-check the root-cause assumption.

### Commits and pull requests

- No mention of AI, assistants or generation tools anywhere: code, comments, commit messages, pull
  request text. No author lines in code. No `Co-Authored-By` trailers.
- Commit as the repository owner's GitHub identity. Squash-merge with an explicit title and message.
- One topic per pull request, described by what changes for the user and how it was verified.
- A pull request merges when Core CI is green; the owner has authorized this for agent-opened PRs.

## Local environment (owner's Windows machine)

- PowerShell 7: `D:\Program Files\PowerShell\7\pwsh.exe`. PowerShell syntax only, no Bash quoting.
- Repository: `D:\Documents\GitHub\fcitx5-windows-next`; toolchains under `out\toolchains`
  (`fast\` holds CMake, Ninja, LLVM, sccache; `rust\cargo-home` and `rust\rustup-home` hold Rust).
- Cargo is the pinned huacnlee/cargo installed by `tools/prepare-rust.ps1`
  (`FCITX_SHARED_CARGO=0` restores stock Cargo). It ignores `CARGO_TARGET_DIR` and writes to
  `<worktree>\target`.
- The Rust version is pinned in `rust-toolchain.toml`; bump it and the crates with
  `tools/update-rust-dependencies.py`, never by editing workflows.
- Build and test: `./tools/build.ps1 bootstrap`, then `./tools/build.ps1 test -Architecture x64`
  (`-FastRelease` skips LTO for iteration). Packages: `./tools/build.ps1 package`.

## Final report

At the end of a session report only: what changed for the user, the pull requests, the checks that
ran and their results, anything that could not be verified and why, and the next item in the
backlog.
