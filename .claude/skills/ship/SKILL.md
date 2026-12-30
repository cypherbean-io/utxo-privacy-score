---
name: ship
description: Push the current branch and open a pull request whose title and description become the squash commit on the default branch. Runs pre-push checks and stops before merge.
disable-model-invocation: true
argument-hint: "[optional: draft | ready]"
---

## First, verify it is safe to push

Run each of these and read the output before doing anything else:

- `git status --short` - the tree must be clean. If it is not, stop.
- `git rev-parse --abbrev-ref origin/HEAD` - the default branch, for example `origin/main`.
  Use that name, without `origin/`, for `<default>` below. If the command fails, run
  `git remote set-head origin --auto` and try again.
- `git rev-parse --abbrev-ref HEAD` - never push `<default>`, `main` or `master`. Stop if
  that is the current branch and tell me to make a branch first.
- `git remote -v` - confirm `origin` points at the expected repository. If the push target
  would be anything other than a named remote you can see here, stop.
- `git fetch origin` - the checks below compare against `origin/<default>`, and this clone's
  copy may be old or missing.
- `git log origin/<default>..HEAD --oneline` - the commits about to be published. They
  become one commit on `<default>`, so they must add up to one logical change. If they hold
  unrelated changes (a refactor and a feature, two separate fixes), stop and propose how to
  split them into separate branches.
- `git diff --stat origin/<default>...HEAD` - if more than about 400 lines changed outside
  lockfiles, generated code, and test fixtures, say so and ask whether to split before
  pushing. A large PR becomes a large single commit to review, bisect, and revert.
- `git diff origin/<default>...HEAD` - scan for secrets, debug statements, and commented-out
  code. If you find any, stop; do not push. If the diff changes `.github/workflows/` or
  agent configuration (`CLAUDE.md`, `AGENTS.md`, `.claude/`, `.mcp.json`),
  say so: list those files under Security in the PR description, so the code owners
  review them as the instructions they are.

Then run the project's check suite (the commands are in `CLAUDE.md`) and paste the output
here. Do not push on a red suite.

## Push

Run `git push -u origin <branch>` as a command of its own. If the remote has moved on,
report it and stop. Do not force push or rebase: if the branch conflicts with `<default>`,
merge `origin/<default>` into it. Leave the branch's commits as they are: GitHub squashes
them at merge, so tidying them changes nothing on `<default>`.

## Open the PR

This repository squash-merges, and the PR title and description become the commit message
on `<default>`. Write both for someone running `git log` a year from now, person or agent, who
never saw this branch.

Follow `.github/pull_request_template.md` if it exists. Draw the content from the commits,
from the spec, and from the issue if `/slice` resolved one.

- **Title:** one Conventional Commit subject, `type(scope): summary`, in the imperative,
  at most 65 characters, leaving room for the ` (#N)` GitHub adds to the commit subject.
- **Body:** lead with why the change was needed, then what changed, as prose. Delete the
  template's HTML comments and any section with nothing to say. Comments and empty
  headings left in the description end up in the commit message.
- **Verification:** one line per check, the command and its result, for example
  ``test: `pnpm vitest run` 142 passed``. Not the full log: CI keeps that, and the
  description becomes history. The full output belongs in this session, above.
- **Links:** `Closes #N` only if this PR fully resolves the issue; otherwise `Refs #N`.
  Name the spec by its path under `docs/specs/`. If it is still `SPEC.md`, name it by its
  title and section instead, because `SPEC.md` will be archived under another name.
- **Attribution:** if any commit on the branch carries a `Co-Authored-By:` trailer, end
  the description with a blank line and the same trailer lines, once each. The branch
  commits' trailers are not part of a squash message built from the description.
- Open it as a draft unless I passed `ready` in $ARGUMENTS. Use the session's GitHub tool
  for creating pull requests if it has one. Otherwise write the body to `plans/pr-body.md`,
  which git ignores, and call the REST API with the real owner, repository and branches:
  `gh api repos/OWNER/REPO/pulls -f title='...' -f head=BRANCH -f base=DEFAULT -F draft=true -F body=@plans/pr-body.md`.
  Not `gh pr create`: it uses GraphQL, which fails in a cloud session. If neither route
  works, print the title and body for me to open the pull request in the browser.

## Stop

Report the PR URL. Remind me to merge with **Squash and merge**, to read the commit
message GitHub fills in before confirming, and to have the description updated first if
later commits changed what the PR does.

Do not merge by any route, a GitHub tool or `gh api` included, do not enable auto-merge,
and do not add reviewers. That is my call.
