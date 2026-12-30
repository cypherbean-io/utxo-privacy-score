#!/usr/bin/env bash
# PreToolUse hook (matcher: Read|Grep)
# Refuses to read files that hold secrets: the ones the Read deny rules in settings.json
# name, and Terraform or OpenTofu state and plans. The rules come first. This one still works where they don't apply, because some
# machines ignore a repository's permission rules. guard-bash.sh does the same for commands.
# Exit 2 = block; the stderr message is fed back to Claude as feedback.
#
# FAILS CLOSED: blocks when neither jq nor python3 is available, when the input isn't
# JSON, and when a Read names no file.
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

block() { echo "Blocked by repo policy: $1" >&2; exit 2; }

if ! TOOL=$(extract tool_name); then
  echo "Blocked: this repository's protect-reads hook couldn't read the tool input. It needs jq or python3 and JSON input. Install one, or remove the hook from .claude/settings.json." >&2
  exit 2
fi

ROOT="${CLAUDE_PROJECT_DIR:-$PWD}"
ROOT="${ROOT//\\//}"; ROOT="${ROOT%/}"
REAL_ROOT=$(cd "$ROOT" 2>/dev/null && pwd -P)
shopt -s nocasematch   # macOS and Windows usually ignore letter case in file names

check() {   # $1 = a file, a folder, or the file pattern of a Grep
  local p="${1//\\//}"
  case "${p##*/}" in
    .env|.env.local|.env.*.local|.env.production|.env.prod|.env.staging|.env.stage|.env\*|.env.\*|*.pem|*.key|*.p12|id_rsa|id_ed25519|*.tfstate|*.tfstate.*|*.tfplan)
      block "'$1' holds secrets, and what you read becomes part of the conversation. Read .env.example for the names, or ask the user for what you need." ;;
  esac
  for root in "$ROOT/" "$REAL_ROOT/" ./ ""; do
    case "$p" in
      "$root"secrets|"$root"secrets/*) block "'$1' is in secrets/, and what you read becomes part of the conversation. Ask the user for what you need." ;;
    esac
  done
}

if [ "$TOOL" = Grep ]; then
  check "$(extract tool_input.path)"
  check "$(extract tool_input.glob)"
else
  FILE_PATH=$(extract tool_input.file_path)
  [ -n "$FILE_PATH" ] || block "this repository's protect-reads hook found no file path in the tool input, so it can't check the read"
  check "$FILE_PATH"
fi

exit 0
