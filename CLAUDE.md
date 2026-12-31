# UTXO privacy score

<!-- Target: under 200 lines. If it grows past that, move topics into
     .claude/rules/<topic>.md with `paths:` frontmatter so they load on demand.
     HTML comments like this one are stripped before Claude sees the file. -->

A desktop app (Tauri 2, Rust, plain HTML and JavaScript) for people who run their own Bitcoin node.
You paste one coin. The app asks your own Electrum server about it and shows a score out of 100 for
how hard that coin is to link to your other coins, with the reasons. It must never ask anyone but
that server, keep anything about a coin, or hide that it could not check something. `SPEC.md` holds
the design and the slices.

## Commands

<!-- The highest-value lines in this file. Claude cannot guess these. -->

| Task | Command |
| --- | --- |
| Install | `cargo fetch --locked` |
| Run the app | `cargo run --locked -p utxo-privacy-score` |
| Test (all) | `cargo test --workspace --locked` |
| Test (single file) | `cargo test --locked -p utxo-privacy-score --test window` |
| Lint | `cargo fmt --all --check && cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Typecheck | `cargo check --workspace --all-targets --locked` |
| Build | `cargo build --release --locked -p utxo-privacy-score --features tauri/custom-protocol` |
| Audit | `cargo audit` |

Prefer running a single test file over the whole suite while iterating.

## Decisions and invariants

<!-- Only what Claude cannot learn by reading the code: decisions made outside the repo,
     invariants that must hold, and places where the code misleads. Not a directory
     listing or an architecture tour: Claude reads the tree itself. -->

Three rules that always hold (`SPEC.md` section 4):

1. The app connects only to the one server the user saved. No name lookups, update checks,
   telemetry or links that open a browser.
2. Nothing about a coin reaches the disk or a log. Error texts never contain a coin, an address or
   an amount.
3. Missing data is never hidden: the score then reads "At most N" and names what is missing.
   Contradictory data counts against the coin or ends the check.

Decisions:

- `crates/score` has no network, files or clock, so its rules can be tested without a server.
  `crates/electrum` has no files.
- `app/` has no `capabilities/` folder and no plugins. That is what keeps Tauri's built-in commands
  out of the page's reach. Don't add either.
- `ui/` uses no npm, and places text with `textContent`, never as HTML. Rust builds every
  answer the window shows.
- The packages in `SPEC.md` 3.8 are approved. Each enters `Cargo.toml` with the slice that first
  uses it.
- `tests/harness` speaks WebDriver itself: a client library would be one more dependency.

## Conventions

- `unsafe` is forbidden in every crate. Clippy warnings are errors.
- A new crate takes its version, edition and lints from the workspace, like the others.

## Workflow

- Work in plan mode for anything touching more than two files.
- Every change ships with a test. Run the relevant tests before calling a task done,
  and show the output rather than asserting success.
- Commit messages and pull request titles are Conventional Commits: `type(scope): summary`,
  scope optional. Types: `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`, `ci`,
  `chore`, `revert`. Branches are `type/short-slug` with the same types, for example
  `fix/login-timeout`.
- Never commit or push to the default branch; open a PR.
- Run `git commit` and `git push` as two separate commands. The secret scan reads the
  commits just before the push.

## Cloud sessions

<!-- Claude Code sets CLAUDE_CODE_REMOTE in cloud sessions (claude.ai/code) only.
     .claude/SETTINGS-NOTES.md has the cloud environment's settings. -->

These apply when `echo "$CLAUDE_CODE_REMOTE"` prints `true`. Anywhere else ignore this
section, and push only when the user asks.

- Each session runs on a fresh clone, on a VM that is thrown away, and unpushed work is
  lost with it. Commit and push the branch when a piece of work is done, and before you
  stop to ask something.
- A session starts on a generated `claude/...` branch: rename it before its first push, with
  `git branch -m fix/login-timeout`. The user wants this in every session, so it replaces
  the branch name in the session's own instructions. Keep the name of a branch that is
  already on GitHub. If a push under the new name is refused, push the generated name
  instead and say so.
- For GitHub, use the session's GitHub tools, or `gh api repos/OWNER/REPO/...` if it has
  none. `gh pr` and `gh issue` fail: they use GraphQL, which the session's proxy refuses.
- The user has no shell on this VM. When the cloud environment needs a change (a variable,
  a domain, the setup script), say exactly what to enter in its settings.
- A tool that the VM lacks and later sessions need goes into `.claude/cloud-setup.sh`, with a pinned
  version that has been public for at least 7 days. The whole script has to finish within about
  five minutes. The environment runs its own copy: after pushing, propose the file's text as its
  setup script, or give it to the user to paste.

## Guardrails

<!-- Reminders only. Enforcement lives in .claude/settings.json and .claude/hooks/. -->

- Never read, print, or copy the contents of `.env*`, `secrets/**`, or any
  private key. Read `.env.example` for variable *names* only.
- Do not add a dependency without asking first. Justify it and check its transitive
  footprint.
- Do not edit `.github/workflows/**` or `.claude/**` without an explicit request. One exception,
  which the user approved for all sessions: update `.claude/cloud-setup.sh` without asking when the
  cloud environment needs another tool. It covers no other file, no new project dependency, and not
  the environment's own settings.

## Gotchas

<!-- Append here whenever a correction has to be given twice. Over time this becomes
     the highest-signal part of the file. -->

- A release build without `--features tauri/custom-protocol` still counts as a development build for
  Tauri. The Build command above has it.
- `rustfmt.toml` repeats the workspace's edition for the format hook, which doesn't read `Cargo.toml`.
  Change both together.
- The window test needs `Xvfb`, `tauri-driver` and `WebKitWebDriver`, and fails without them. It runs
  on Linux only.
- On Linux, `crates/electrum/tests/connect.rs` needs `strace`, and fails without it.
- `app/tests/start.rs` starts the real app on every system. It needs `ps` and `lsof` on Linux and
  macOS, and `Xvfb` on Linux. With `APP_TO_TEST` set to a full path it tests that file, not cargo's
  build: CI names the download it just packed.
- `ci.yml` pins Rust, `tauri-driver`, `cargo-audit` and `zizmor` by hand, because Dependabot doesn't
  update them. `.claude/cloud-setup.sh` installs the same `tauri-driver` and `cargo-audit`: change
  both together.
