#!/usr/bin/env bash
# SessionStart hook (matcher: startup|resume)
# For cloud sessions only: on a person's machine it does nothing.
# Every cloud session starts from a fresh clone, so this installs the project's
# dependencies from its lockfiles. A lockfile that has not changed since the last
# successful install is skipped, which keeps resumed sessions fast.
#
# Claude sees what this prints, so it prints one line per step; the full output is in $LOG.
# Must not stop the session: always exits 0.
# Tools the VM lacks belong in .claude/cloud-setup.sh, which is cached between sessions.
set -uo pipefail

[ "${CLAUDE_CODE_REMOTE:-}" = true ] || exit 0
cd "${CLAUDE_PROJECT_DIR:-$PWD}" 2>/dev/null || exit 0

LOG="${TMPDIR:-/tmp}/session-start.log"
: > "$LOG"
STAMPS="$(git rev-parse --git-dir 2>/dev/null || echo "${TMPDIR:-/tmp}")/claude-scaffold/deps"
mkdir -p "$STAMPS" 2>/dev/null

# deps <lockfile> <command...> — run the command when the lockfile exists and has changed
deps() {
  local lock="$1" sum stamp; shift
  [ -f "$lock" ] || return 0
  sum=$(sha256sum < "$lock")
  stamp="$STAMPS/${lock//\//_}"
  [ "$(cat "$stamp" 2>/dev/null)" = "$sum" ] && return 0
  printf '\n$ %s\n' "$*" >> "$LOG"
  if "$@" >> "$LOG" 2>&1 < /dev/null; then
    printf '%s' "$sum" > "$stamp"
    echo "session-start: $* succeeded"
  else
    echo "session-start: $* FAILED, dependencies may be missing. Output: $LOG"
  fi
}

# One entry per lockfile at the repo root. Add lines for workspaces kept elsewhere, and for
# services the tests need (service postgresql start, docker compose up -d).
deps package-lock.json npm ci
deps pnpm-lock.yaml    pnpm install --frozen-lockfile
if [ -f .yarnrc.yml ]; then
  deps yarn.lock       yarn install --immutable
else
  deps yarn.lock       yarn install --frozen-lockfile
fi
deps bun.lock          bun install --frozen-lockfile
deps uv.lock           uv sync --frozen
deps poetry.lock       poetry install --no-interaction
deps requirements.txt  pip install -r requirements.txt
deps go.sum            go mod download
deps Cargo.lock        cargo fetch --locked
deps Gemfile.lock      bundle install
deps composer.lock     composer install --no-interaction

missing=""
for t in gitleaks; do
  command -v "$t" >/dev/null 2>&1 || missing="$missing $t"
done
if [ -n "$missing" ]; then
  echo "session-start: not installed on this VM:$missing. The install commands are in .claude/cloud-setup.sh; the user can paste that file into the cloud environment's setup script so every session has them."
fi
exit 0
