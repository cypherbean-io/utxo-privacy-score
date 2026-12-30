---
paths:
  - "**/.github/workflows/**"
  - "**/.github/actions/**"
  - "**/docs/ci/**"
---

# GitHub Actions

A workflow can run with the repository's token and secrets as soon as it is pushed, before
anyone reviews it. So on the user's machine you cannot write under `.github/workflows/`:
draft workflows under `docs/ci/` for a person to review and move. In a cloud session you can,
and the push that contains one asks the user first. There, commit workflow changes separately
and push everything else before them, so other work doesn't wait for the answer.

Hold every workflow to these rules:

- Pin every action, `actions/*` included, to the full 40-character commit SHA from the
  action's own repository (not a fork), with the version in a trailing comment:
  `uses: actions/checkout@<sha> # v4.2.2`. Dependabot keeps the pins current.
- Start from `permissions: {}` at the top level and grant each job only what it needs.
  `id-token: write` only on the job that assumes a cloud role through OIDC.
- `actions/checkout` with `persist-credentials: false` unless the job pushes.
- Never put `${{ github.event.* }}`, `${{ github.head_ref }}` or other caller-controlled
  values straight into `run:`. Pass them through `env:` and quote the variable.
- No `pull_request_target` or `workflow_run` job that checks out or runs the PR's code.
- Cloud access through OIDC, never stored keys. Container images pinned by digest.
- Run `zizmor` on the workflow and fix its findings before proposing it.
