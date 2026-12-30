#!/usr/bin/env bash
# PreToolUse hook (matcher: Bash)
# Deterministic backstop against destructive and exfiltration-shaped commands.
# Defense in depth, and defeatable (variables, encodings, indirection). The controls
# that hold are permission deny rules, the ruleset on the default branch, and an OS-level
# boundary: the Bash sandbox, or the VM or container the session runs in.
#
# It guards a person's machine and a cloud session alike. CLOUD, below, marks what differs.
#
# FAILS CLOSED: blocks when neither jq nor python3 is available, when the input isn't
# JSON, and when it holds no command, rather than silently allowing every command.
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
  echo "Blocked: this repository's guard-bash hook couldn't read the tool input. It needs jq or python3 and JSON input. Install one, or remove the hook from .claude/settings.json." >&2
  exit 2
fi
if [ -z "$CMD" ]; then
  echo "Blocked: this repository's guard-bash hook found no command in the tool input, so it can't check it." >&2
  exit 2
fi

block() { echo "Blocked by repo policy: $1" >&2; exit 2; }

# ask <reason> — leave it to the user. It ends the script, so every block comes before it.
ask() {
  if [ -n "$JQ" ]; then
    "$JQ" -n --arg why "$1" '{hookSpecificOutput: {hookEventName: "PreToolUse", permissionDecision: "ask", permissionDecisionReason: $why}}'
  else
    "$PY" -I -c 'import json,sys
print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": sys.argv[1]}}))' "$1"
  fi || block "this command needs the user's approval, and the guard-bash hook couldn't ask for it"
  exit 0
}

# Claude Code sets CLAUDE_CODE_REMOTE=true in cloud sessions only. The VM there is thrown
# away, and unpushed work goes with it, so a push must not wait for an answer. The user has
# no shell on it either, so Claude can edit workflows, package manager settings and the
# provider lock file, which are reviewed in the pull request.
CLOUD=0
if [ "${CLAUDE_CODE_REMOTE:-}" = true ]; then CLOUD=1; fi

# The git questions below are about the folder the session is in. In a worktree, that isn't
# the project's folder.
cd "${CLAUDE_PROJECT_DIR:-$PWD}" 2>/dev/null || true
SESSION_DIR=$(extract cwd 2>/dev/null)
if [ -n "$SESSION_DIR" ] && git -C "$SESSION_DIR" rev-parse --git-dir >/dev/null 2>&1; then
  cd "$SESSION_DIR" 2>/dev/null || true
fi

BSNL='\'$'\n'; CMD="${CMD//"$BSNL"/ }"     # join lines continued with a backslash

# git's global options (-C <path>, -c <key=value>, --git-dir=..., --no-pager, ...) sit
# between "git" and the subcommand, where the checks below would miss them:
# "git -C . push --force" is a force push too. GITCMD is the command with those options
# taken out, and the git checks look at both forms.
without_git_options() { sed -E 's/(^|[^[:alnum:]_.-])git(([[:space:]]+(-C|-c)[[:space:]]+[^[:space:];&|]+)|([[:space:]]+--(git-dir|work-tree|namespace|config-env)(=[^[:space:];&|]+|[[:space:]]+[^[:space:];&|]+))|([[:space:]]+(--no-pager|-P|--paginate|-p|--bare|--no-replace-objects|--literal-pathspecs|--glob-pathspecs|--noglob-pathspecs|--icase-pathspecs|--no-optional-locks)))+/\1git/g'; }
GITCMD=$(without_git_options <<<"$CMD")
GITCHECK="$CMD"$'\n'"$GITCMD"

# What comes before a program's name where a command starts. The name can have a path, or the
# backslash that skips an alias: /bin/rm and \rm are rm too.
PROG='(^|[;&|[:space:](])(\\|[^[:space:];&|(]*bin/)?'

# Recursive deletion of anything above the working tree: a recursive flag in any
# position (-rf, -f -r, --recursive) and a target that starts at /, ~, $HOME or ..
# A full path to something in this repository or in /tmp is fine, so RMCMD has those made
# relative. Not /tmp/* or /tmp/$x, which can be all of /tmp, and not when a path has a /..
RMCMD="$CMD"
UP='/\.\.([^.]|$)'
if ! [[ "$CMD" =~ $UP ]]; then
  ROOT="${CLAUDE_PROJECT_DIR:-$PWD}"; ROOT="${ROOT%/}/"
  case "${HOME:-}/" in
    "$ROOT"*) ;;     # the repository is the home folder, or a folder above it
    *) RMCMD="${RMCMD//"$ROOT"/./}" ;;
  esac
  RMCMD=$(sed -E "s#(^|[[:space:]\"'])(/private)?/tmp/([[:alnum:]_.@%+-])#\\1./\\3#g" <<<"$RMCMD")
fi
if grep -Eq "$PROG"'rm[[:space:]]([^;&|]*[[:space:]])?(-[a-zA-Z]*[rR][a-zA-Z]*|--recursive)([[:space:]]|$)' <<<"$CMD" \
   && grep -Eq "$PROG"'rm[[:space:]]([^;&|]*[[:space:]])?["'"'"']?(/|~|\$HOME|\$\{HOME\}|\.\.)' <<<"$RMCMD"; then
  block "recursive delete outside the working tree"
fi

# The shell drops quotes and backslashes before a program sees its arguments. UNQUOTED is
# the command read that way: quotes and escapes taken out, and the spaces and separators
# inside them turned into _. It goes line by line, and q carries an open quote to the next:
# macOS's awk takes seconds to step through one long string.
#
# The apostrophe in "# don't" or in the text of a <<HEREDOC opens no quote. Taken for one, it
# would hide the commands after it. So comments are left out, and heredoc text stays as it is.
# ansi is for $'it\'s', the one place where a backslash counts between single quotes, and the
# (( is for $((1<<3)), which is no heredoc.
# A quote or heredoc still open at the end means that this read the command wrong: then, and
# when awk fails, the command as written is checked as well.
UNQUOTED=$(awk '
  BEGIN { sq = "\047" }
  done < docs {     # inside a heredoc, up to the line that ends it
    line = $0; if (tabs[done + 1]) sub(/^\t+/, "", line)
    if (line == ends[done + 1]) done++
    print; next
  }
  { n = length($0); joined = 0; last = (q == "" ? " " : "_")
    for (i = 1; i <= n; i++) {
      c = substr($0, i, 1); lit = (q != "")
      if (c == "\\" && (q != sq || ansi)) { if (i == n) { joined = 1; break }; c = substr($0, ++i, 1); lit = 1 }
      else if (q == "" && (c == "\"" || c == sq)) { q = c; ansi = (c == sq && last == "$"); last = "_"; continue }
      else if (c == q) { q = ""; continue }
      else if (q == "" && c == "#" && last ~ /[[:space:];&|(]/) break
      else if (q == "" && c == "<" && substr($0, i, 3) == "<<<") { c = "<<<"; i += 2 }
      else if (q == "" && c == "<" && substr($0, 1, i) !~ /\(\([^)]*$/ && match(substr($0, i), /^<<-?[ \t]*[^[:space:];&|()<>]+/)) {
        c = substr($0, i, RLENGTH); i += RLENGTH - 1
        docs++; tabs[docs] = (c ~ /^<<-/)
        ends[docs] = c; sub(/^<<-?[ \t]*/, "", ends[docs]); gsub(/["\047\\]/, "", ends[docs])
      }
      last = (lit ? "_" : substr(c, length(c)))
      printf "%s", (lit && c ~ /[[:space:];&|]/ ? "_" : c)
    }
    if (!joined) printf "%s", (q == "" ? "\n" : "_")
  }
  END { exit (q != "" || done < docs) }' <<<"$CMD" 2>/dev/null) || UNQUOTED="$UNQUOTED"$'\n'"$CMD"

# RUNS is what the command runs, without what it only mentions: "git push" in a commit
# message or a search is no push. A quoted command that a shell runs counts in full.
RUNS=$(without_git_options <<<"$UNQUOTED")
grep -Eq '(^|[;&|[:space:](/])((ba|z|da|k)?sh|eval|xargs)[[:space:]]|(\$\(|`)[^)`]*(git|gh|curl)[[:space:]]' <<<"$CMD" \
  && RUNS="$RUNS"$'\n'"$GITCMD"

# Remote code execution: a download that a shell runs, piped (curl ... | sudo bash) or as its
# argument (bash -c "$(curl ...)", bash <(curl ...)). Not curl ... | sha256sum. RUNS is read
# too, because an & inside a quoted URL ends the command in CMD.
grep -Eq '(curl|wget|fetch)[^|;&]*(\|[^|;&]+)*\|&?[[:space:]]*((sudo|env)([[:space:]]+-[^[:space:];&|]+)*[[:space:]]+)*([^[:space:];&|]*/)?(ba|z|k|da)?sh([[:space:];&|)"'"'"'`]|$)' <<<"$CMD"$'\n'"$RUNS" \
  && block "downloading and piping to a shell"
grep -Eq '(^|[;&|[:space:](/"'"'"'])(ba|z|k|da)?sh[[:space:]]+(-[a-z]+[[:space:]]+)*["'"'"']?([$<]\(|`)[[:space:]]*(curl|wget)[[:space:]]' <<<"$CMD"$'\n'"$RUNS" \
  && block "downloading a script and running it in a shell"

# Printing a file that holds secrets: cat .env, grep KEY .env.local, base64 < tls.key. These
# are the files the Read deny rules in settings.json name; protect-reads.sh covers the Read
# tool. Commands that only use such a file (source .env, cp .env.example .env, docker run
# --env-file .env) are left alone, and so is a search pattern (grep .env README.md).
# What $(...) and backticks run is read a second time, because it can sit inside quotes.
if awk '
  function secret(p,   b) {
    p = tolower(p); b = p; sub(/^.*\//, "", b)
    return b ~ /^\.env(\.local|\..+\.local|\.prod(uction)?|\.stag(e|ing)|\.?\*)?$/ || b ~ /\.(pem|key|p12)$/ \
        || b == "id_rsa" || b == "id_ed25519" || p ~ /^(\.\/)?secrets\/./
  }
  {
    n = split($0, part, /[;&|()`]/)
    for (s = 1; s <= n; s++) {
      gsub(/</, " < ", part[s]); gsub(/>/, " > ", part[s])
      m = split(part[s], w, " "); cmd = ""; prints = 0; pattern = 0
      for (i = 1; i <= m; i++) {
        if (w[i] == "<") { if (secret(w[i + 1])) found = 1; i++; continue }
        if (w[i] == ">") { while (w[i] == ">") i++; continue }
        if (cmd == "") {
          if (w[i] ~ /=/ || w[i] ~ /^(sudo|env|command|exec|nohup|time|nice|if|then|else|while|do|!)$/ || w[i] == "{") continue
          cmd = w[i]; sub(/^.*\//, "", cmd)
          pattern = (cmd ~ /^(grep|egrep|fgrep|rg|ag|awk|sed|jq|yq)$/)   # the first argument is not a file
          prints = pattern || (cmd ~ /^(cat|tac|nl|head|tail|less|more|bat|cut|sort|uniq|strings|xxd|od|hexdump|base64|diff)$/)
          continue
        }
        if (!prints) continue
        if (w[i] ~ /^-/) {
          if (w[i] == "-e" || w[i] == "-f") { pattern = 0; i++ }
          else if (w[i] ~ /^-[ABCmn]$/ && cmd ~ /grep$|^rg$/ && w[i + 1] ~ /^[0-9]+$/) i++
          continue
        }
        if (pattern) { pattern = 0; continue }
        if (secret(w[i])) found = 1
      }
    }
  }
  END { exit !found }' <<<"$UNQUOTED"$'\n'"$(grep -Eo '(\$\(|`)[^()`]*' <<<"$CMD")" 2>/dev/null; then
  block "printing a file that holds secrets, which would put them in the conversation. Read .env.example for the names, or ask the user for what you need"
fi

# Reading credential stores through the shell. Letter case is ignored (-i) here and for the
# protected paths below: macOS and Windows usually ignore it in file names.
grep -Eqi '(\.ssh/|\.aws/(credentials|sso/|cli/)|\.gnupg|\.netrc|\.git-credentials|id_rsa|id_ed25519)' <<<"$CMD" \
  && block "touching a credential store"
[ "$CLOUD" -eq 0 ] && grep -Eqi '\.npmrc' <<<"$CMD" \
  && block "touching .npmrc, which can hold a registry token; ask the user to make this change"
# A repository can have an .azure/ or .kube/ folder of its own, so these count only in a
# home folder. So does .npmrc in a cloud session, where Claude may edit the repository's.
HOMEDIR='(~[[:alnum:]_.-]*|\$HOME|\$\{HOME\}|/root|/(home|Users)/[^/[:space:]]+)["'"'"']?'
grep -Eqi "${HOMEDIR}/\.((kube|azure|config/(gcloud|gh))([/[:space:]\"']|\$)|docker/config\.json|config/containers/auth\.json|pypirc|npmrc)" <<<"$CMD" \
  && block "touching a credential store"
# Commands that print a stored credential
grep -Eq '(^|[^[:alnum:]_-])(gh[[:space:]]+auth[[:space:]]+token|gcloud[[:space:]]+auth[[:space:]]+(application-default[[:space:]]+)?print-(access|identity)-token|az[[:space:]]+account[[:space:]]+get-access-token|kubectl[[:space:]]+config[[:space:]]+view[^;&|]*--raw|git[[:space:]]+credential(-[[:alnum:]]+)?[[:space:]]+(fill|get)|security[[:space:]]+(find-(generic|internet)-password|dump-keychain))([[:space:]]|$|[;&|)])' <<<"$GITCHECK" \
  && block "printing a stored credential; ask the user to run the command that needs it"

# Dumping the environment (classic exfiltration precursor): env, printenv or set, with no
# command of their own to run, into a pipe, a file or another command's arguments. Not
# "set -e; make | tail" or "env CI=1 npm test > log", which print something else.
ASSIGN='[A-Za-z_][A-Za-z0-9_]*=[^[:space:];&|]*'
RUNNER='(sudo|command|exec|time|nohup|nice|xargs|timeout[[:space:]]+[^[:space:]]+)([[:space:]]+-[^[:space:]]+)*'
DUMP="(env([[:space:]]+(-u[[:space:]]+[^[:space:];&|]+|-[^[:space:];&|]+|${ASSIGN}))*|printenv([[:space:]]+[^[:space:];&|<>]+)*|set)"
ENVCMD=$(sed -E 's#[[:space:]]*2>(&1|[[:space:]]*/dev/null)##g' <<<"$CMD")
grep -Eq "(^|[;&|({\`]|[[:space:]](then|do|else)[[:space:]])[[:space:]]*((${ASSIGN}|${RUNNER})[[:space:]]+)*([^[:space:];&|]*/)?${DUMP}[[:space:]]*([1&]?>|\|([^|]|\$))" <<<"$ENVCMD" \
  && block "dumping the environment into another command"
grep -Eq '([$<]\(|`)[[:space:]]*(env|printenv|set)[[:space:]]*(\)|`)' <<<"$CMD" \
  && block "dumping the environment into another command"

# History rewriting / force push, in every spelling: --force and its lease variants, -f,
# a +refspec, and deleting remote branches (--delete, -d, :branch, --prune).
# push_with <pattern> — a git push has this argument. In what the command runs, a quote or a
# separator can follow it directly: bash -c 'git push --force'
push_with() {
  grep -Eq "git[[:space:]]+push[^;&|]*[[:space:]]($1)([[:space:]=]|\$)" <<<"$GITCHECK" \
    || grep -Eq "git[[:space:]]+push[^;&|]*[[:space:]]($1)([[:space:]=;&|)\"'\`]|\$)" <<<"$RUNS"
}
push_with '--force[a-z-]*|-f|-[a-zA-Z]*f[a-zA-Z]*' \
  && block "force push"
grep -Eq 'git[[:space:]]+push[^;&|]*[[:space:]]\+[^[:space:]]' <<<"$GITCHECK" \
  && block "force push (a +refspec overwrites the remote branch)"
{ push_with '--delete|-d|--prune' || grep -Eq 'git[[:space:]]+push[^;&|]*[[:space:]]:[^[:space:]]' <<<"$GITCHECK"; } \
  && block "deleting a remote branch"
grep -Eq 'git[[:space:]]+(subtree[[:space:]]([^;&|]*[[:space:]])?push|send-pack|http-push)([[:space:];&|)"'"'"']|$)' <<<"$RUNS" \
  && block "pushing with something other than git push, which the checks before a push don't see"

grep -Eq 'git[[:space:]]+push[^;&|]*(https?://|git@|ssh://)' <<<"$GITCHECK" \
  && block "git push to an explicit URL rather than a named remote"

grep -Eq 'git[[:space:]]+remote[[:space:]]+(add|set-url)' <<<"$GITCHECK" \
  && block "changing git remotes"
grep -Eq 'git[[:space:]]+(reset[[:space:]]+--hard[[:space:]]+origin|filter-branch|push[^;&|]*--mirror)' <<<"$GITCHECK" \
  && block "destructive git history operation"

# The default branch changes through a pull request that the user merges.
DEFAULT=$(git symbolic-ref --quiet --short refs/remotes/origin/HEAD 2>/dev/null)
DEFAULT="${DEFAULT#origin/}"
MAIN='main|master'
[ -n "$DEFAULT" ] && MAIN="$MAIN|$(sed 's/[][\.*^$+?(){}|]/\\&/g' <<<"$DEFAULT")"
MAIN_MSG="pushing to the default branch. Push a branch, and let the user merge the pull request"

# Named in the push: origin main, HEAD:main, HEAD:heads/main, refs/heads/main
grep -Eq "git[[:space:]]+push[^;&|]*[[:space:]:+]((refs/)?heads/)?(${MAIN})([[:space:];&|)\"']|\$)" <<<"$RUNS" \
  && block "$MAIN_MSG"
grep -Eq 'git[[:space:]]+push[^;&|]*[[:space:]]--(all|branches)([[:space:]]|$)' <<<"$RUNS" \
  && block "pushing every branch; push one branch by name"

# Not named, while the default branch is checked out: git push, git push -u origin HEAD.
# The same command can switch branch, or rename it, before it pushes.
push_from() {
  local branch args word verb new last
  branch=$(git symbolic-ref --quiet --short HEAD 2>/dev/null)
  set -f
  while IFS= read -r args; do
    verb=""; new=0; last=""
    for word in $args; do
      case "$word" in
        git) continue ;;
        checkout|switch|branch) if [ -z "$verb" ]; then verb="$word"; continue; fi ;;
        --) break ;;
        -b|-B|-c|-C|-m|-M|--create|--force-create|--orphan|--move) new=1; continue ;;
        -*) continue ;;
      esac
      last="$word"
      [ "$verb" = branch ] || break     # git branch -m <old> <new>: the new name is the last
    done
    if [ -z "$last" ]; then continue
    elif [ "$new" -eq 1 ]; then branch="$last"
    elif [ "$verb" = branch ]; then continue
    elif git show-ref --verify --quiet "refs/heads/$last" || git show-ref --verify --quiet "refs/remotes/origin/$last"; then branch="$last"
    elif git show-ref --verify --quiet "refs/remotes/$last"; then branch="${last#*/}"
    fi
  done < <(grep -Eo 'git[[:space:]]+(checkout|switch|branch)[[:space:]][^;&|)]*' <<<"$RUNS")
  set +f
  printf '%s' "$branch"
}
if grep -Eq 'git[[:space:]]+push' <<<"$RUNS" && [[ "$(push_from)" =~ ^(${MAIN})$ ]]; then
  set -f
  while IFS= read -r args; do
    # The first word is the remote, the rest is what to push. Some options take a value.
    n=0; head=0; skip=0
    for word in $args; do
      if [ "$skip" -eq 1 ]; then skip=0; continue; fi
      case "$word" in
        -o|--push-option|--repo|--receive-pack|--exec) skip=1; continue ;;
        -*) continue ;;
      esac
      n=$((n + 1))
      if [ "$n" -gt 1 ]; then case "$word" in HEAD|@) head=1 ;; esac; fi
    done
    if [ "$n" -lt 2 ] || [ "$head" -eq 1 ]; then block "$MAIN_MSG"; fi
  done < <(grep -Eo 'git[[:space:]]+push([[:space:]][^;&|)]*)?' <<<"$RUNS" \
             | sed -E 's/^git[[:space:]]+push//; s/[0-9]*[<>].*$//')
  set +f
fi

# Merging, releasing and repository administration on GitHub are the user's. Pull requests,
# comments and labels stay open. R is gh's option for another repository.
WHOSE="that is the user's to do on GitHub"
R='([[:space:]]+(-R|--repo)([[:space:]]+|=)[^[:space:]]+)*'
grep -Eq "(^|[^[:alnum:]_-])gh${R}[[:space:]]+(pr${R}[[:space:]]+merge|release${R}[[:space:]]+(create|edit|delete|upload)|repo[[:space:]]+(edit|delete|rename|archive)|(secret|variable)${R}[[:space:]]+(set|delete)|workflow${R}[[:space:]]+(run|enable|disable))([[:space:]\"']|\$)" <<<"$RUNS" \
  && block "gh merge, release, repository, secret or workflow command; $WHOSE"

# API calls that write. gh api posts as soon as it is given fields; curl does with data.
if grep -Eq '(^|[^[:alnum:]_-])gh[[:space:]]+api[[:space:]]|api\.github\.com' <<<"$RUNS"; then
  SHORT='-[FdT]'
  grep -Eq '(^|[^[:alnum:]_-])gh[[:space:]]+api[[:space:]]' <<<"$RUNS" && SHORT='-[fFdT]'
  METHOD='[[:space:]](-X|--method|--request)[[:space:]=]*["'\'']?'
  writes=0
  if grep -Eiq "${METHOD}(POST|PUT|PATCH|DELETE)" <<<"$RUNS"; then writes=1
  elif grep -Eq "[[:space:]](${SHORT}|(--form|--input|--data[a-z-]*|--json|--upload-file|--field|--raw-field)([[:space:]=]|\$))" <<<"$RUNS" \
       && ! grep -Eiq "${METHOD}GET" <<<"$RUNS"; then writes=1
  fi
  if [ "$writes" -eq 1 ]; then
    REPO='repos/[^/[:space:]]+/[^/[:space:]"'\'']+'
    grep -Eq "${REPO}/([^[:space:]\"']*/)?(merge|merges|merge-upstream|contents|git/refs|releases|rulesets|protection|collaborators|invitations|hooks|keys|dispatches|transfer|environments|actions/(secrets|variables|permissions|runners|workflows))([/?[:space:]\"']|\$)" <<<"$RUNS" \
      && block "a GitHub API call that merges, writes to a branch, releases, or changes the repository's settings; $WHOSE"
    grep -Eq "${REPO}[\"']?([[:space:]]|\$)" <<<"$RUNS" \
      && block "a GitHub API call that changes or deletes the repository; $WHOSE"
  fi
  # The same through GraphQL, where the call is named inside the query.
  grep -Eq '(mergePullRequest|enablePullRequestAutoMerge|enqueuePullRequest|mergeBranch|createCommitOnBranch|(create|update|delete)Refs?|(create|update|delete)(BranchProtectionRule|RepositoryRuleset)|(update|delete|archive|transfer)Repository)[[:space:]]*\(' <<<"$CMD" \
    && block "a GitHub GraphQL call that merges, writes to a branch, or changes the repository's settings; $WHOSE"
fi

# Writing the scaffold's own controls, or git's hooks and config, through the shell.
# protect-files.sh covers Claude's file tools; this covers redirects, tee, sed -i and file
# commands that name one of these paths. It matches text, so it is a backstop: a script that
# opens the file itself gets past it. Lockfiles are left out on purpose, because package
# managers rewrite them as part of normal work.
CONTROLS='\.claude/(settings[^/[:space:]"'"'"']*|hooks/[^[:space:]"'"'"']*|hooks([[:space:]"'"'"']|$)|stop-checks|scaffold-manifest)|(^|[/[:space:]"'"'"'])CODEOWNERS([^[:alnum:]_.-]|$)|\.gitleaksignore|\.gitleaks\.toml|\.mcp\.json|\.git/(hooks|config)'
if [ "$CLOUD" -eq 1 ]; then
  PROTECTED_RE="($CONTROLS)"
  HOW="change it with the Edit or Write tool, which asks the user first; to delete or move it, ask the user"
else
  PROTECTED_RE="($CONTROLS|\.github/workflows|\.npmrc|\.yarnrc\.yml|bunfig\.toml|uv\.toml|pip\.conf)"
  HOW="ask the user to make this change"
fi
if grep -Eqi "$PROTECTED_RE" <<<"$CMD"; then
  grep -Eqi ">>?[[:space:]]*[\"']?[^[:space:];&|]*${PROTECTED_RE}" <<<"$CMD" \
    && block "redirecting output into a protected file; $HOW"
  grep -Eq "$PROG"'(tee|cp|mv|rm|rmdir|unlink|ln|install|truncate|touch|chmod|chown|dd)([[:space:]]|$)' <<<"$CMD" \
    && block "a file command on a protected path (hooks, settings, stop-checks, CODEOWNERS, .git/hooks and the like); $HOW"
  grep -Eq "$PROG"'(sed|perl|ruby)[[:space:]]+([^;&|]*[[:space:]])?-[a-zA-Z]*i' <<<"$CMD" \
    && block "editing a protected file in place; $HOW"
  # git checkout -b only makes a branch, so it is taken out first.
  # Not a pipe into grep -q: that stops reading at a match, sed fails on a long command, and
  # with pipefail the match would count as none.
  grep -Eq 'git[[:space:]]+(checkout|restore|rm|mv|apply)([[:space:]]|$)' \
    <<<"$(sed -E 's/git[[:space:]]+checkout[[:space:]]+-b[[:space:]]//g' <<<"$GITCHECK")" \
    && block "a git command that would rewrite a protected file; $HOW"
fi

# git diff, log and show can write their output to any file with --output, and the
# permission rules approve git diff and git log without review.
# UNQUOTED also catches "--output=x" and --out\put=x, which git sees as --output.
GIT_OUTPUT='git([[:space:]]+-[^[:space:]]+([[:space:]]+[^-[:space:];&|][^[:space:];&|]*)?)*[[:space:]]+(diff|log|show|whatchanged|range-diff)[^;&|]*[[:space:]]["'"'"']?--output([=[:space:]"'"'"']|$)'
grep -Eq "$GIT_OUTPUT" <<<"$GITCHECK"$'\n'"$UNQUOTED" \
  && block "git --output writes to a file; print the output instead"

# Publishing
grep -Eq '(npm|pnpm|yarn|bun|cargo|uv|poetry)[[:space:]]+publish|twine[[:space:]]+upload|gem[[:space:]]+push|docker[[:space:]]+(image[[:space:]]+)?push|docker[[:space:]][^;&|]*[[:space:]]--push([[:space:]=]|$)' <<<"$CMD" \
  && block "publishing a package or image"

# Reverse shells / raw sockets
grep -Eq "$PROG"'(nc|ncat|netcat|socat)([[:space:]]|$)' <<<"$CMD" \
  && block "raw socket tool"

# Widening permissions
grep -Eq 'chmod[[:space:]]+(-[a-zA-Z]+[[:space:]]+)?(777|a\+rwx|o\+w)' <<<"$CMD" \
  && block "world-writable chmod"

# --- Pushes ------------------------------------------------------------------------
# This runs before the command does, so the commits have to exist already: here for the
# workflow check, and in scan-secrets.sh for the secret scan.
if grep -Eq 'git[[:space:]]+push([[:space:];&|)"'"'"']|$)' <<<"$RUNS"; then
  grep -Eq 'git[[:space:]]+(commit|merge|cherry-pick|revert|rebase|am|pull)([[:space:]]|$)' <<<"$RUNS" \
    && block "run git push as a command of its own, after the commit, so that what it publishes can be checked first"

  # A pushed workflow can run with the repository's token and secrets before anyone reviews
  # the pull request, however the file was written. So that push always asks the user. A
  # fresh clone has only this session's branches; on a person's machine old ones pile up.
  if [ "$CLOUD" -eq 1 ]; then refs="--branches HEAD"; else refs="HEAD"; fi
  workflows=$(git log --name-only --format= $refs --not --remotes -- .github/workflows .github/actions 2>/dev/null | sort -u | paste -s -d ' ' -)
  [ -n "$workflows" ] \
    && ask "This push publishes GitHub Actions changes: $workflows. They can run with the repository's token and secrets before the pull request is reviewed. Read the diff before you allow it."
  [ "$CLOUD" -eq 0 ] && ask "This push publishes your commits to the remote repository."
fi

# git's settings can name programs that git runs, and on a person's machine they stay.
[ "$CLOUD" -eq 0 ] && grep -Eq 'git[[:space:]]+config([[:space:]]|$)' <<<"$RUNS" \
  && ask "git config changes how git behaves on this machine, and some settings run a program."
[ "$CLOUD" -eq 0 ] && grep -Eq '(^|[;&|(])[[:space:]]*([A-Za-z_][A-Za-z0-9_]*=[^[:space:]]*[[:space:]]+)*([^[:space:];&|(]*/)?claude([[:space:]]|$)' <<<"$RUNS" \
  && ask "This starts Claude Code or changes its setup, and what it does then is outside this session's guards."
[ -n "${LATER:-}" ] && ask "$LATER"

exit 0
