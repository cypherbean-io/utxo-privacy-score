#!/usr/bin/env bash
# PreToolUse hook (matcher: Edit|Write|NotebookEdit)
# Decides about edits to sensitive or agent-configuration paths:
#
# - on a person's machine, blocks them, and asks before Claude changes its own instructions
# - in a cloud session, asks before Claude changes what keeps the session in bounds. The
#   clone is fresh and the user has no shell there, so the rest is left to the review of
#   the pull request, and guard-bash.sh asks before a push that changes a workflow
#
# Exit 2 = block; the stderr message is fed back to Claude as feedback.
#
# FAILS CLOSED: blocks when neither jq nor python3 is available, when the input isn't
# JSON, and when it names no file, rather than silently allowing the edit.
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

if ! FILE_PATH=$(extract tool_input.file_path); then
  echo "Blocked: this repository's protect-files hook couldn't read the tool input. It needs jq or python3 and JSON input. Install one, or remove the hook from .claude/settings.json." >&2
  exit 2
fi
[ -z "$FILE_PATH" ] && FILE_PATH=$(extract tool_input.notebook_path)
if [ -z "$FILE_PATH" ]; then
  echo "Blocked: this repository's protect-files hook found no file path in the tool input, so it can't check the edit." >&2
  exit 2
fi

# Normalize Windows separators so the patterns below match.
FILE_PATH="${FILE_PATH//\\//}"
NAME="${FILE_PATH##*/}"

block() {
  echo "Blocked: '$FILE_PATH' $1. Ask the user to make this change, or explain why it is required and let them do it." >&2
  exit 2
}
ask() {   # $1 = the reason, as plain text without quotes or backslashes
  printf '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"%s"}}\n' "$1"
  exit 0
}

# macOS and Windows usually ignore letter case in file names, so .Claude/Settings.json is
# .claude/settings.json there. Every match below ignores it too, on every system.
shopt -s nocasematch

# The patterns are about files in this repository, not the folders it was cloned into: a
# clone in ~/team-secrets/app or app.git/feature must not match as a whole. So a path is
# checked from the repository's root, and a path outside the repository in full.
CHECK="$FILE_PATH"
ROOT="${CLAUDE_PROJECT_DIR:-$PWD}"
for r in "$ROOT" "$(cd "$ROOT" 2>/dev/null && pwd -P)"; do
  r="${r//\\//}"; r="${r%/}"
  r="${r%/.claude}"   # when the repository is ~/.claude itself, its settings still match
  if [ -n "$r" ] && [[ "$FILE_PATH" == "$r"/* ]]; then
    CHECK="${FILE_PATH:${#r}+1}"
    break
  fi
done

# What keeps a session in bounds. Claude Code reloads some of these as soon as they change.
CONTROLS=(
  ".claude/settings"
  ".claude/hooks/"
  ".claude/scaffold-manifest"
  ".claude/stop-checks"
  ".gitleaksignore"
  ".gitleaks.toml"
  ".mcp.json"
)
control=""
if [[ "$NAME" == CODEOWNERS ]]; then control="CODEOWNERS"; fi
for pattern in "${CONTROLS[@]}"; do
  if [[ "$CHECK" == *"$pattern"* ]]; then control="$pattern"; fi
done

# Claude Code sets CLAUDE_CODE_REMOTE=true in cloud sessions only.
if [ "${CLAUDE_CODE_REMOTE:-}" = true ]; then
  if [ -n "$control" ]; then ask "This file is one of the controls that keep the session in bounds. Read the change before you allow it."; fi
  exit 0
fi
if [ -n "$control" ]; then block "matches protected pattern '$control'"; fi

# Environment files by name: .env and .env.<anything>, except the templates that exist
# to be committed. .envrc runs code whenever direnv loads it.
case "$NAME" in
  .env.example|.env.sample|.env.template) ;;
  .env|.env.*|.envrc) block "is an environment file" ;;
esac

PROTECTED=(
  "secrets/"
  ".git/"
  ".github/workflows/"
  ".npmrc"
  ".yarnrc.yml"
  "bunfig.toml"
  "uv.toml"
  "pip.conf"
  "id_rsa"
  ".pem"
  ".p12"
  ".keystore"
  "package-lock.json"
  "pnpm-lock.yaml"
  "yarn.lock"
  "Cargo.lock"
  "poetry.lock"
  "go.sum"
)

for pattern in "${PROTECTED[@]}"; do
  if [[ "$CHECK" == *"$pattern"* ]]; then
    block "matches protected pattern '$pattern'"
  fi
done

# Claude's own instructions steer every later session, so a prompt injection that wrote
# itself into one would come back each time.
instructions=0
case "$NAME" in CLAUDE.md|CLAUDE.local.md|AGENTS.md) instructions=1 ;; esac
for pattern in .claude/skills/ .claude/agents/ .claude/rules/ .claude/commands/; do
  if [[ "$CHECK" == *"$pattern"* ]]; then instructions=1; fi
done
if [ "$instructions" -eq 1 ]; then ask "This file steers every later Claude Code session. Read the change before you allow it."; fi

exit 0
