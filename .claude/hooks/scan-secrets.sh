#!/usr/bin/env bash
# PreToolUse hook (matcher: Bash)
# Scans for secrets with gitleaks, and blocks the command when the scan does not pass.
# Findings are redacted before Claude sees them.
#
# - Before a `git push`: the commits that the remote doesn't have yet. This is the scan
#   that counts, because a secret that was pushed has to be rotated. guard-bash.sh makes
#   sure that the push is a command of its own, so the commits exist when this runs.
# - Before a `git commit`: what it is about to record. It finds a secret while it is still
#   easy to take out. Skipped when gitleaks isn't installed.
#
# It picks out these commands itself instead of using the hook's `if` field, because
# `if` fails open on a command it cannot parse.
#
# FAILS CLOSED: a push is blocked when gitleaks is missing, and either one when both jq and
# python3 are missing or the input can't be read. LEAK_SCAN=off turns the scan off: in the
# env of .claude/settings.local.json for one machine, or in a cloud environment's variables.
set -uo pipefail

INPUT=$(cat)

# Tools come from the system folders first. A folder earlier on PATH can be writable by
# this user (nvm's bin, ~/.local/bin), and a jq planted there that prints nothing would
# switch this check off. PATH is the last resort, for machines that keep them elsewhere.
find_tool() {
  local d
  for d in /usr/bin /bin /usr/local/bin /opt/homebrew/bin; do
    if [ -x "$d/$1" ]; then printf '%s' "$d/$1"; return 0; fi
  done
  command -v "$1" 2>/dev/null
}
JQ=$(find_tool jq || true)
PY=$(find_tool python3 || true)

extract() {   # $1 = dotted path, e.g. tool_input.command
  if [ -n "$JQ" ]; then
    printf '%s' "$INPUT" | "$JQ" -r ".$1 | strings"
  elif [ -n "$PY" ]; then
    printf '%s' "$INPUT" | "$PY" -I -c 'import json,sys
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(1)
for k in sys.argv[1].split("."):
    d = d.get(k) if isinstance(d, dict) else None
print(d if isinstance(d, str) else "")' "$1"
  else
    return 1
  fi
}

if ! CMD=$(extract tool_input.command); then
  echo "Blocked: this repository's scan-secrets hook couldn't read the tool input. It needs jq or python3 and JSON input. Install one, or remove the hook from .claude/settings.json." >&2
  exit 2
fi
if [ -z "$CMD" ]; then
  echo "Blocked: this repository's scan-secrets hook found no command in the tool input, so it can't tell whether it commits or pushes." >&2
  exit 2
fi
BSNL='\'$'\n'; CMD="${CMD//"$BSNL"/ }"     # join lines continued with a backslash

# Only commits and pushes. A false match (`git log --grep commit`) just runs a harmless scan.
# The subcommand can follow git's global options: git -C . push
G='(^|[^[:alnum:]_.-])git([[:space:]]+(-C|-c|--git-dir|--work-tree|--namespace|--config-env)[[:space:]]+[^[:space:];&|]+|[[:space:]]+-[^[:space:];&|]+)*[[:space:]]+'
commits=0; pushes=0
grep -Eq '(^|[^[:alnum:]_.-])git([[:space:]]+[^;&|[:space:]]+)*[[:space:]]+commit([[:space:]]|$)' <<<"$CMD" && commits=1
grep -Eq "${G}push([[:space:];&|)\"']|\$)" <<<"$CMD" && pushes=1
[ "$commits$pushes" = 00 ] && exit 0

# SECRET_SCAN is the older name. Claude Code's environment scrub removes it before this runs.
[ "${LEAK_SCAN:-${SECRET_SCAN:-}}" = off ] && exit 0

CLOUD=0   # Claude Code sets CLAUDE_CODE_REMOTE=true in cloud sessions only
if [ "${CLAUDE_CODE_REMOTE:-}" = true ]; then CLOUD=1; fi

GITLEAKS=$(find_tool gitleaks || true)
if [ -z "$GITLEAKS" ]; then
  [ "$pushes" -eq 0 ] && exit 0
  if [ "$CLOUD" -eq 1 ]; then
    cat >&2 <<'MSG'
Blocked: every push is scanned for secrets with gitleaks, and it isn't installed on this VM. Install it, then push again:

  GOBIN=/usr/local/bin go install github.com/zricethezav/gitleaks/v8@v8.30.1

Tell the user that pasting .claude/cloud-setup.sh into the environment's setup script installs it for every session. If the install can't work here, stop and tell the user that this work is not pushed yet; they can set LEAK_SCAN=off in the environment's variables.
MSG
  else
    echo "Blocked: every push is scanned for secrets with gitleaks, and it isn't installed on this machine. Ask the user to install it (https://github.com/gitleaks/gitleaks), or to set LEAK_SCAN=off in the env of .claude/settings.local.json for this machine." >&2
  fi
  exit 2
fi

# The repository the session is in: in a worktree, that isn't the project's folder. From its
# root, where gitleaks looks for .gitleaks.toml and .gitleaksignore.
cd "${CLAUDE_PROJECT_DIR:-$PWD}" 2>/dev/null || true
SESSION_DIR=$(extract cwd 2>/dev/null)
TOP=$(git -C "${SESSION_DIR:-.}" rev-parse --show-toplevel 2>/dev/null)
[ -n "$TOP" ] && cd "$TOP" 2>/dev/null

# gitleaks 8.19+ has `git`; older releases only `protect` and `detect`
NEW_GITLEAKS=0
"$GITLEAKS" git --help >/dev/null 2>&1 && NEW_GITLEAKS=1
scan() {
  if [ "$NEW_GITLEAKS" -eq 1 ]; then
    "$GITLEAKS" git --pre-commit --redact --no-banner --verbose "$@" .
  else
    "$GITLEAKS" protect --redact --no-banner --verbose "$@"
  fi
}
scan_commits() {   # $1 = which ones, as arguments for git log
  if [ "$NEW_GITLEAKS" -eq 1 ]; then
    "$GITLEAKS" git --redact --no-banner --verbose --log-opts="$1" .
  else
    "$GITLEAKS" detect --redact --no-banner --verbose --log-opts="$1" --source .
  fi
}

# Does the commit record more than the index? `git commit -a`, and a commit that names
# files (`git commit -m x README.md`, -o/--only, -i/--include, --pathspec-from-file),
# record those files as they are on disk, staged or not. Answers 1 (scan unstaged changes
# too) or 0. Without python3 to read the command's quoting, it answers 1.
records_worktree() {
  [ -n "$PY" ] || { echo 1; return; }
  "$PY" -I - "$CMD" <<'PYCOMMIT' 2>/dev/null || echo 1
import os, shlex, sys

lex = shlex.shlex(sys.argv[1], posix=True, punctuation_chars=True)
lex.whitespace_split = True
toks = list(lex)
SEPARATORS = {";", "&&", "||", "|", "&", "(", ")", "|&", ";;"}
GLOBAL_WITH_VALUE = {"-C", "-c", "--git-dir", "--work-tree", "--namespace", "--config-env"}
LONG_WITH_VALUE = {"--message", "--file", "--author", "--date", "--fixup", "--squash",
                   "--template", "--cleanup", "--trailer", "--reuse-message",
                   "--reedit-message", "--pathspec-from-file"}
SHORT_WITH_VALUE = set("mFCct")
SHORT_OPTIONAL_VALUE = set("Su")   # -S<keyid>, -u<mode>: the rest of the word is the value
WORKTREE_LONG = {"--all", "--only", "--include", "--pathspec-from-file"}
WORKTREE_SHORT = set("aoi")

def commit_reads_worktree(args):
    i = 0
    while i < len(args):
        a = args[i]
        if a == "--":
            return len(args) > i + 1
        if a.startswith("--"):
            name = a.split("=", 1)[0]
            if name in WORKTREE_LONG:
                return True
            if name in LONG_WITH_VALUE and "=" not in a:
                i += 1
        elif a.startswith("-") and len(a) > 1:
            for j, ch in enumerate(a[1:], 1):
                if ch in WORKTREE_SHORT:
                    return True
                if ch in SHORT_WITH_VALUE:
                    if j == len(a) - 1:
                        i += 1
                    break
                if ch in SHORT_OPTIONAL_VALUE:
                    break
        else:
            return True          # a pathspec
        i += 1
    return False

def without_redirects(seg):
    out, skip = [], False
    for n, t in enumerate(seg):
        if skip:
            skip = False
            continue
        if t and set(t) <= set("<>&") and ("<" in t or ">" in t):
            skip = not t.endswith("&") or t in (">&", "<&")
            if out and out[-1].isdigit():
                out.pop()        # the 2 in 2>&1
            continue
        out.append(t)
    return out

segment = []
for t in toks + [";"]:
    if t not in SEPARATORS:
        segment.append(t)
        continue
    segment = without_redirects(segment)
    k = 0
    while k < len(segment) and "=" in segment[k] and not segment[k].startswith("-"):
        k += 1                   # leading VAR=value assignments
    if k < len(segment) and os.path.basename(segment[k]) == "git":
        k += 1
        while k < len(segment) and segment[k].startswith("-"):
            opt = segment[k]
            k += 2 if (opt in GLOBAL_WITH_VALUE) else 1
        if k < len(segment) and segment[k] == "commit":
            if commit_reads_worktree(segment[k + 1:]):
                print(1)
                sys.exit(0)
    segment = []
print(0)
PYCOMMIT
}

# failed <exit code> <gitleaks output> <what to do about it>
failed() {
  printf 'Blocked: the secret scan did not pass (gitleaks exit %s). Its output, with secret values redacted:\n\n%s\n\n%s If this is a false positive, tell the user; do not add an ignore entry yourself.\n' \
    "$1" "$(printf '%s\n' "$2" | tail -n 40)" "$3" >&2
  exit 2
}

if [ "$commits" -eq 1 ]; then
  out=$(scan --staged 2>&1); rc=$?
  if [ "$rc" -eq 0 ] && [ "$(records_worktree)" != 0 ]; then
    out=$(scan 2>&1); rc=$?
  fi
  [ "$rc" -eq 0 ] || failed "$rc" "$out" "Remove the secret and load it from the environment or a secret manager, then stage again."
fi

if [ "$pushes" -eq 1 ]; then
  if [ "$CLOUD" -eq 1 ]; then
    # A fresh clone has only this session's branches, so all of them can be scanned. Without
    # any remote-tracking branch, "not on the remote" would mean the whole history.
    refs="--branches HEAD"
    if [ -z "$(git for-each-ref --count=1 refs/remotes 2>/dev/null)" ]; then
      timeout 30 git fetch --quiet origin 2>/dev/null || true
    fi
  else
    # On a person's machine old branches pile up, and a finding in one of those would block
    # every push. So: the current branch, and what the command names.
    refs="HEAD"
  fi
  case "$CMD" in *--tags*) refs="$refs --tags" ;; esac
  set -f
  for word in $(printf '%s' "$CMD" | tr "\"':+;&|()\n\t" '           '); do
    case "$word" in -*) continue ;; esac
    # A branch, a tag or a commit
    commit=$(git rev-parse --verify --quiet "$word^{commit}" 2>/dev/null) && refs="$refs $commit"
  done
  set +f
  out=$(scan_commits "$refs --not --remotes" 2>&1); rc=$?
  [ "$rc" -eq 0 ] || failed "$rc" "$out" "The secret is in a commit, so a new commit that deletes it is not enough: rewrite the unpushed commits (git reset --soft @{upstream}, or the commit before the finding), load the value from the environment instead, and commit again."
fi
exit 0
