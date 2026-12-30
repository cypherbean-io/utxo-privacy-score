---
name: commit
description: Stage, review, and commit the current changes with a Conventional Commit message. In a cloud session, also push the branch.
disable-model-invocation: true
allowed-tools: Bash(git add *) Bash(git commit *) Bash(git status *) Bash(git diff *)
---

## First, gather state

Run `git status --short`, `git diff --cached`, and `git diff`, and read the output before
doing anything else.

## Instructions

1. If nothing is staged, stage only files belonging to one logical change. Never
   `git add -A` without first listing what it would include.
2. Scan the diff for secrets, debug statements, commented-out code, and stray TODOs.
   Stop and report if you find any; do not commit.
3. Write a Conventional Commit message: `type(scope): summary` under 72 characters, then
   a body explaining *why*, not *what*.
4. Commit, on a `type/short-slug` branch. Create one if you are on the default branch.
5. Push only in a cloud session, where `echo "$CLAUDE_CODE_REMOTE"` prints `true`. That VM is
   thrown away, and a commit that was not pushed goes with it. First rename a generated
   `claude/...` branch that was never pushed (`git branch -m <new-name>`). Then, as a
   separate command, run `git push -u origin HEAD`. Anywhere else, do not push.
6. Do not open a pull request: that is `/ship`. Report the branch, the commit hash, whether
   it is pushed, and a one-line summary.
