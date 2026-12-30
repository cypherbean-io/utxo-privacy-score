# What this project's settings.json can and cannot do

`.claude/settings.json` applies to everyone who works in this repo. It takes precedence over
your own `~/.claude/settings.json`; `.claude/settings.local.json` and command-line flags take
precedence over it ([docs](https://code.claude.com/docs/en/settings.md)). If your
organization uses managed settings, they may override the settings here. Check the live
picture with `/status` (which settings sources are in force) and `claude doctor` (what got
dropped).

## Local and cloud sessions

This repo is set up for sessions on your own machine and for
[cloud sessions](https://code.claude.com/docs/en/claude-code-on-the-web.md) alike. A cloud
session runs on a fresh clone, on a VM that is thrown away. You have no shell there, and work
that isn't pushed is lost with it. `settings.json` can't tell the two apart, so whatever has to
differ is in the hooks: Claude Code sets `CLAUDE_CODE_REMOTE=true` in cloud sessions only.

| | On your machine | In a cloud session |
|---|---|---|
| Pushing a branch | Asks you | Goes through; asks only when it publishes a change to `.github/workflows/` or `.github/actions/` |
| The default branch, force pushes, other remotes | Blocked | Blocked |
| Merges, releases, secrets and repository settings, through `gh` or GitHub's API | Blocked | Blocked |
| Publishing packages and images | Blocked | Blocked |
| Secret scan | Every push, and every commit if gitleaks is installed | The same |
| Hooks, settings, `stop-checks`, gitleaks files, `.mcp.json`, CODEOWNERS | Claude can't edit them | Asks you |
| Workflows, package manager settings, lockfiles, `.env*` | Claude can't edit them | Allowed. The pull request shows them, and the push asks about workflows |
| `CLAUDE.md`, `AGENTS.md`, skills, subagents, rules | Asks you | Allowed. The pull request shows them |
| `git config`, starting `claude` | Asks you | Allowed |
| Dependencies | You install them | `session-start.sh` installs them from the lockfiles |

The local column is the stricter one, and it also applies when the variable is missing.

**The branch ruleset on GitHub is the control that holds everywhere.** Set it up first, with
nobody on its bypass list: a cloud session acts as the GitHub account connected to your
claude.ai account, and a rule that account can bypass doesn't stop Claude. In a private repo
rulesets need GitHub Pro, Team or Enterprise; on GitHub Free nothing there stops a push to the
default branch. GitHub also never lets authors approve their own pull requests. If Claude opens
them as you, a required approval has to come from someone else, or you connect a separate GitHub
account for Claude, with access to only the repos it works on.

### Which cloud sessions read these files

Hooks and permission rules load only in a session started with **this repository alone**.
These start without them
([docs](https://code.claude.com/docs/en/cloud-environments.md#what-carries-over-from-your-setup)):

- cloud threads in a [project](https://code.claude.com/docs/en/claude-projects.md#what-threads-pick-up-from-your-repositories)
- sessions with several repositories, or one added later
- Claude Tag, PR Steward and approvals classifier sessions

There, `CLAUDE.md` still applies, but only the GitHub ruleset and the cloud environment
enforce anything. In every cloud session, `allow` rules from a repository, your own
`~/.claude/settings.json` and `.claude/settings.local.json` do nothing.

### The cloud environment

Set at [claude.ai/code](https://claude.ai/code), in the environment's settings:

- **Setup script:** paste `.claude/cloud-setup.sh`. Without it Claude has to install
  gitleaks itself before the first push of every session.
- **Network access:** *Limited*, plus the domains the project needs. The VM's network
  limits are what contain a prompt injection there, so avoid *Full*.
- **Environment variables:** anyone who can use the environment can read them, and so can
  every command Claude runs. Put API keys under **Network secrets** instead: they stay
  outside the VM.
- `LEAK_SCAN=off` and `STOP_CHECKS=off`, set there, turn off the secret scan and the Stop
  hook. Claude cannot change them.
- **Plugins:** add `security-guidance` at
  [claude.ai/customize/plugins](https://claude.ai/customize/plugins). Enabling it in this
  repo's settings doesn't install it on the VM. It reads
  `.claude/claude-security-guidance.md` and `.claude/security-patterns.json` from here.

## The permission lists

Rules from every settings file are combined, and deny is checked first, then ask, then
allow. So an allow rule in your own settings can't undo a deny rule here. The `deny` and
`ask` rules apply right away, the `allow` rules once you trust the folder.

The allow list leaves out `rg`, `fd` and `tree` on purpose: `fd -x` and `rg --pre` run a
program and `tree -o` writes a file, and a narrow allow rule approves a call without the
auto mode classifier seeing it. `git diff` and `git log` stay, and `guard-bash.sh` blocks
their `--output`, which writes to any file. Claude searches with its own Grep and Glob
tools anyway.

## Where plans go

`plansDirectory` makes plan mode save its plans in `plans/`, which `.gitignore` lists. Claude
Code's default is `~/.claude/plans`, and the deny rule `Edit(~/.claude/**)` blocks that. To keep
yours somewhere else, set `plansDirectory` in `.claude/settings.local.json`. The path is relative
to the project root and has to stay inside it, or Claude Code
[goes back to its default](https://code.claude.com/docs/en/settings-reference.md). To share a
plan, copy it to a folder that git tracks.

## Claude asks before it changes its own instructions

On your machine, `protect-files.sh` asks you before Claude edits `CLAUDE.md`, `AGENTS.md`, or
anything in `.claude/skills/`, `agents/`, `rules/` and `commands/`. These files steer every
later session, so a prompt injection that wrote itself into one would come back each time. In
auto mode a write under `.claude/` goes to the classifier rather than to you, and
`CLAUDE.md` is not a protected path at all, so without the hook nothing would ask.
`/kickoff` and a new Gotchas line prompt you, which is the point; an unattended
session stops at that prompt until you answer it. In a cloud session these edits go through,
and you review them in the pull request.

## Permission mode: auto

This file does not set `permissions.defaultMode`, so interactive terminal and VS Code
sessions start in auto mode (Claude Code 2.1.283+): a classifier model reviews each action
instead of prompting you for routine ones. How that sits with the rest of this policy:

- **Deny rules apply in every mode**, auto included.
- **Ask rules that match command text still prompt, and so does a hook that asks.** The push
  in `/ship` is still yours to approve on your machine.
- **Broad allow rules are dropped** while in auto mode (`Bash(*)` and similar); narrow
  ones like `Bash(git status)` stay.
- **What the classifier blocks by default** includes `curl | bash`, force pushes,
  `git reset --hard`, production deploys and migrations, IAM grants, and merging
  unapproved PRs. **What it allows** includes reading `.env` (the deny rule here stops
  that) and pushing to branches of this repository.
- **It is a judgment, and it can be wrong.** It replaces the routine prompts, not the
  hooks or deny rules, which stay the controls you rely on.
- **Writes to `.claude/` and `.git/` go to the classifier** instead of prompting you, so
  the scaffold relies on hooks and ask rules for its own files (see *Claude cannot
  change the scaffold's own controls by itself*).
- **Tune it in `~/.claude/settings.json`.** The classifier ignores `autoMode` in project
  settings. Keep `"$defaults"` in every list you set, or your entries replace the
  built-in rules instead of adding to them.
- **`claude -p` starts in Manual** (2.1.302+). Pass `--permission-mode auto` for a
  non-interactive run that should use the classifier.
- **With the environment scrub on, every session starts in Manual.** See the end of *The Bash
  sandbox is your choice*.
- **To keep sessions in Manual:** `"defaultMode": "default"` under `permissions` in your
  own `~/.claude/settings.json`.

## The Bash sandbox is your choice

This file doesn't set `sandbox`, so each machine decides. Claude Code's
[Bash sandbox](https://code.claude.com/docs/en/sandboxing.md) is off until you turn it on:
run `/sandbox` for this repo, or set `sandbox.enabled` in `~/.claude/settings.json` for all
of yours. Turn it on unless Claude Code already runs in a VM or container that holds
nothing you would mind losing. On Linux it needs bubblewrap and socat; without them commands
run unsandboxed, unless you also set `sandbox.failIfUnavailable`.

While the sandbox is off:

- `sandbox.credentials` deny and mask rules do not apply. Nothing unsets credential
  environment variables before a Bash command runs.
- There is no network egress allowlist on Bash. Outbound requests are governed only by
  auto mode's classifier and by whatever the machine's network permits.
- The permission deny rules still cover Claude's Read tool and the Bash commands it
  recognizes as file reads, but not an arbitrary script that opens a file itself.

`CLAUDE_CODE_SUBPROCESS_ENV_SCRUB` works with or without the sandbox. Set to `"1"` in the
`env` of your `~/.claude/settings.json`, it strips credential-looking variables from Bash
commands and hooks, and on Linux runs Bash in its own PID namespace. It leaves `GH_TOKEN` and
`GITHUB_TOKEN` in place, so keep the GitHub token narrow. Know what else it does before you
set it:

- **Every session starts in Manual**, whatever `defaultMode` says, so you're asked about what
  auto mode would have decided. In a terminal, `Shift+Tab` still switches to auto mode.
  `claude -p` can't use it at all, even with `--permission-mode auto`.
- **On Linux and WSL2 it switches off the sandbox's built-in list of hidden credentials**, so
  sandboxed commands can read `~/.ssh` and `~/.aws` again. If you use both, add an entry like
  `{ "path": "~/.ssh", "mode": "deny" }` for each such folder to `sandbox.credentials.files`.
- **On Linux, install bubblewrap first.** Without it, Claude Code doesn't start.

## Claude cannot change the scaffold's own controls by itself

The hooks, settings, `stop-checks`, the gitleaks files, `.mcp.json` and CODEOWNERS
are what keep a session in bounds, so Claude must not be able to change them unseen. A
repository's `.git/hooks` and `.git/config` are in the same class: `git status`, `diff`,
`log` and `commit` run without review, and a hook or `core.fsmonitor` set there runs a
program each time. Three layers stop it:

- **`protect-files.sh`** decides about the Edit and Write tools. On your machine it blocks
  these paths, and a few more (workflows, package manager settings, lockfiles, `.env`, keys).
  In a cloud session it asks you, because you have no shell there to make the change yourself.
- **`guard-bash.sh`** blocks shell commands that would write to them: redirects, `tee`,
  `sed -i`, `cp`, `mv`, `rm`, `ln`, `truncate`, `git checkout` or `git restore` of one.
  It reads git commands with their global options taken out, so `git -C . push --force`
  is caught like `git push --force`. It matches command text, so a script that opens the
  file itself gets past it.
- **Permission rules** say the same where they can. `.git/hooks` and `.git/config` have deny
  rules. The others have `ask` rules (`Edit(//**/.claude/hooks/**)` and so on), because a deny
  rule here would also apply in the cloud. On your machine the hook's block comes first.

Workflows and package manager settings have no permission rule at all, for the same reason:
the hooks are what stops an edit to them on your machine.

Auto mode matters here. Claude Code protects `.claude/` and `.git/` itself, but in auto
mode a write there is decided by the classifier instead of prompting you, and files like
CODEOWNERS or `.gitleaksignore` aren't protected paths at all. The hooks and rules are what
hold in every mode.

## This setup assumes an isolated machine

It is written for Claude Code in a cloud session, a VM or a container with nothing
sensitive on it. So it leaves out the controls that protect only the machine and slow
everyday work down. An `ask` rule, for example, stops the session until you answer, in auto
mode too.

| Left out | What still applies |
|---|---|
| The read and write fences, `permissions.blockReadsOutsideWorkingDirectories` and `blockWritesOutsideWorkingDirectories`, which also cover `/tmp` | The deny rules on credential folders, `/etc`, shell startup files and folders on PATH. Auto mode's classifier reviews edits outside the repo |
| Ask rules on `curl`, `wget`, `docker`, `git -c` and global npm installs | The classifier reviews them. Publishing an image is blocked, and a push still asks |

The allow list is longer for the same reason: a command it matches runs without a prompt and
without the classifier's extra round trip.

**On a workstation, or where Claude can reach real credentials or private data, put the
rest back.** Run this on each such machine, in each clone:

```bash
bash init-claude-repo.sh --sensitive
```

It adds the fences and the ask rules to `.claude/settings.local.json`, which git ignores. So
they protect that machine, and don't stop a cloud session or a colleague's VM. In a git
worktree Claude Code reads that file from the main checkout, and so that is where they go. The
write fence needs Claude Code 2.1.314 or later.

With the fences on, `/tmp` is outside too. If a task genuinely reads or writes somewhere else,
add the folder with `/add-dir` for one session, or for good under
`permissions.additionalDirectories` in your own `~/.claude/settings.json`. The read fence also
covers Bash commands Claude Code recognizes as reads; the write fence doesn't cover shell
commands at all. To go back, remove what `--sensitive` added from `settings.local.json`. A
`true` in any settings file applies, and no other file can undo it, so if Claude still can't
leave the repo, look for the line in each one (`/status` shows which are in force), and
restart the session.

## What this file genuinely controls

- **Hooks.** The hooks in `.claude/hooks/` run alongside any in your own settings. While
  the sandbox is off, `protect-files.sh`, `guard-bash.sh` and the permission rules are the
  only deterministic controls that travel with the repo. Treat them as load-bearing. Two
  more:
  - `scan-secrets.sh` runs gitleaks on the commits that a `git push` would publish, and on
    what each `git commit` would record, and blocks the command on a finding, with the values
    redacted. Without gitleaks it blocks pushes and lets commits through: a secret has to be
    rotated once it was pushed, not before. On your machine it scans the current branch and
    the branches that the push names. `LEAK_SCAN=off` in the `env` of
    `.claude/settings.local.json` turns it off for one machine.
  - `guard-bash.sh` and `scan-secrets.sh` run before the command does, so a push has to be a
    command of its own, after the commit. Both match command text: a commit message that names
    a blocked command can be blocked too, so reword it.
  - `stop-check.sh` runs the commands in `.claude/stop-checks` when Claude tries to end
    its turn, and sends it back to work while one fails. The file starts with every line
    commented out, so the hook does nothing until you list your checks: fast ones that deploy
    nothing (typecheck, lint, the quick tests), because they run outside `guard-bash.sh`.
    `STOP_CHECKS=off` in `.claude/settings.local.json` pauses it for one machine.
  - `protect-reads.sh` refuses to read `.env` files, private keys and `secrets/`, and
    `guard-bash.sh` refuses commands that print them (`cat .env`). The `Read` deny rules say
    the same. The hooks repeat it because some machines ignore a repository's rules.
  - `session-start.sh` installs dependencies from the lockfiles at the start of a cloud
    session, once per lockfile version. On your machine it does nothing.
  - The four guards (`protect-files.sh`, `protect-reads.sh`, `guard-bash.sh`,
    `scan-secrets.sh`) are registered with `"onFailure": "block"` and a short `timeout`
    (15 seconds; 120 for the scan). If a script is missing, crashes, hangs, or prints
    malformed output, the tool call is blocked instead of allowed. The default is to let
    it through, and the default timeout is 600 seconds. `onFailure` needs Claude Code
    2.1.295 or later: check `claude --version`, and
    run `claude doctor` to confirm this file still loads on the version you have.
  - They use exec form (`"command": "/bin/bash"` plus `args`), so no shell parses the
    path and the scripts don't need the executable bit. The interpreter is an absolute
    path, and the scripts look for `jq`, `python3` and `gitleaks` in the system folders
    before PATH: see *A program planted on PATH*.
  - Each guard blocks when the tool input names no file or command, rather than reading
    an empty answer as "nothing to check".
- **The security-guidance plugin.** `enabledPlugins` turns it on for this repo but doesn't
  install it: until each person does, it isn't there for them. Run
  `claude plugin install security-guidance@claude-plugins-official --scope project` in each
  clone, or once with `--scope user` for all your projects.
  Its model-backed reviews run on a Claude Opus model. To choose another, set
  `SECURITY_REVIEW_MODEL` and `SG_AGENTIC_MODEL` in the `env` of your own
  `~/.claude/settings.json`: which models are available differs from person to person.
- **Plugins**, skills, subagents, rules, and `CLAUDE.md`.

## A program planted on PATH

Exec form looks `command` up on PATH, and a hook inherits Claude Code's environment. When
a folder early on PATH is writable by the user Claude runs as, as nvm's `bin` folder and
`~/.local/bin` usually are, a `bash`, `jq` or `python3` placed there answers for the real
one in every hook. A fake `jq` that prints nothing turns a guard's check into "no file to
check" and lets the call through. So:

- The hooks here run `/bin/bash`, and the scripts take `jq`, `python3` and `gitleaks`
  from `/usr/bin`, `/bin`, `/usr/local/bin` or `/opt/homebrew/bin` before PATH.
- Start Claude Code by its full path, for example with an alias, so a `claude` placed in one
  of those folders can't stand in for it.

## The formatter hook

`format.sh` formats the whole file after every edit, not just the lines that changed. On a
codebase that is already formatted that is invisible. On one that isn't, Claude's first
one-line fix to a file arrives inside a whole-file style diff.

Repos prepared with `--existing` get the script but not the registration. To opt in, first
run the formatter over the codebase in one dedicated commit and add that commit's hash to
`.git-blame-ignore-revs`, then add this to the `hooks` object in `settings.json`:

```json
"PostToolUse": [
  {
    "matcher": "Edit|Write",
    "hooks": [
      {
        "type": "command",
        "command": "/bin/bash",
        "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/format.sh"],
        "timeout": 60
      }
    ]
  }
]
```

Leave `onFailure` at its default here: a formatter that fails should not block an edit.

## Commands that rewrite this file

`/fewer-permission-prompts` adds allow rules to `.claude/settings.json`, and
`/auto-mode-setup` drafts auto mode configuration. The rules the first adds approve calls
for everyone who works in this repo, so move the ones that are only for you to
`.claude/settings.local.json`. Auto mode configuration belongs in `~/.claude/settings.json`;
the classifier ignores it in project settings.

## Skill tool grants

A skill's `allowed-tools` line approves those tools without a prompt while the skill runs,
even in a folder nobody has trusted. `/commit` uses it for the git commands it needs. Read
that line in any skill you add.

## Model strings

The scaffold names one model: the verifier subagent (`.claude/agents/verifier.md`) runs on
`haiku`, because running checks and reporting them is a mechanical task. `haiku` is an alias,
so it works with every provider: Amazon Bedrock, Google Cloud and Microsoft Foundry have model
IDs of their own. The price is that the model changes when the alias moves. If everyone who
works in this repo can use the same exact ID, you can pin it there instead.

## CODEOWNERS

`.github/CODEOWNERS` names who must review changes to agent configuration: `CLAUDE.md`,
`AGENTS.md`, `.claude/`, `.mcp.json`, and `.github/`. These files steer every session and,
through hooks and settings, run commands on every machine that opens the repo, so they
get the review that code gets. The file only takes effect once the default branch's
ruleset turns on **Require review from Code Owners**, and that needs a second person:
GitHub never lets authors approve their own PRs. On your machine `protect-files.sh` blocks
Claude from editing CODEOWNERS; in a cloud session it asks you.
