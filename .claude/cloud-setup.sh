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

# Anything else the project needs that the VM lacks, for example:
# ( apt-get update && apt-get install -y shellcheck || warn shellcheck ) &

wait
exit 0
