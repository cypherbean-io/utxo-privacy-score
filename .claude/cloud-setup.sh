#!/bin/bash
# Setup script for this repository's cloud environment.
#
# Nothing runs this file by itself. Paste it into the environment's "Setup script" box
# (claude.ai/code, environment settings), and paste it again when it changes. It runs as
# root before Claude Code starts, and its result is cached for about two days, as long as
# it finishes within roughly five minutes.
#
# Everything comes from package registries. GitHub's proxy can refuse downloads from the
# releases page of a repository that isn't attached to the session.
#
# Claude may add a tool here without asking when this project's cloud sessions need one: a
# pinned version, public for at least 7 days. The user approved that for this file (CLAUDE.md,
# Guardrails). The environment runs its own copy, so a change here has to reach it too.
#
# A script that exits non-zero can stop the session from starting, so failures only warn.
# Anyone who can use the environment can read this script: no secrets here.
set -u
export PATH="$PATH:/usr/local/go/bin:/root/.local/bin"
warn() { echo "cloud-setup: $1 did not install" >&2; }

# Secret scan before every push (.claude/hooks/scan-secrets.sh)
( GOBIN=/usr/local/bin go install github.com/zricethezav/gitleaks/v8@v8.30.1 || warn gitleaks ) &

# GitHub Actions linter (.claude/rules/ci.md), no release younger than 7 days
( uv tool install --quiet --exclude-newer "7 days" zizmor || warn zizmor ) &

# npm 11.10 or later, if this repo sets min-release-age in .npmrc: older versions ignore
# the setting without saying so, and the image had npm 10.9 in December 2026.
# ( npm install -g npm@11 || warn npm ) &

# The system web view that Tauri builds against, its test driver, a hidden screen for the window
# test, and strace to list connections
( apt-get update && apt-get install -y --no-install-recommends libwebkit2gtk-4.1-dev \
  webkit2gtk-driver librsvg2-dev libxdo-dev strace xvfb || warn webkit ) &

# Drives the window in tests (tests/harness)
( /root/.cargo/bin/cargo install tauri-driver --version 2.2.0 --locked || warn tauri-driver ) &

# Checks Cargo.lock for known vulnerabilities (.claude/rules/dependencies.md)
( /root/.cargo/bin/cargo install cargo-audit --version 0.23.0 --locked || warn cargo-audit ) &

wait
exit 0
