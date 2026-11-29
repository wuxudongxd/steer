#!/usr/bin/env bash
# Steer end-to-end harness. The test matrix and every scenario ID live in
# docs/STEER-E2E.md; this script automates the scenarios that need no real
# clicks (steer do + hc + files) and prints the rest as SKIP(manual).
#
# Safe by default:
#   - refuses to run unless HC_SESSION=steer-dev and STEER_HOME=/var/tmp/steer-dev/home
#   - every hc call goes through hcx, which refuses anything naming the default session
#   - only read-only scenarios run unless a tier flag is given
#   - steer.json / settings.json are backed up first and restored by an EXIT trap
#   - terminals, tabs and worktrees it creates are recorded and removed on exit (--keep to leave them)
#
# Tiers:
#   ro      reads state only (default)
#   rw      changes Steer settings, creates test terminals with fake CLIs (no network, no model calls)
#   agent   starts real CLIs (agy via PinGate, droid, devin; claude/codex may hit 429)
#   crash   kills the steer-dev core holder (only the one whose socket path contains /steer-dev/)
#   manual  needs LCU or a person: always SKIP(manual) here
#
# Usage:
#   scripts/steer-e2e.sh --list
#   scripts/steer-e2e.sh                      # all ro scenarios
#   scripts/steer-e2e.sh --only E01,S02,V01   # IDs or prefixes (e.g. --only S)
#   scripts/steer-e2e.sh --rw [--agents] [--crash] | --all
#   options: --keep (leave created terminals) --out DIR
#
# bash 3.2 compatible (macOS /bin/bash): no associative arrays, no mapfile.

EXPECT_SESSION=steer-dev
EXPECT_HOME=/var/tmp/steer-dev/home
DEV_APP=/var/tmp/steer-dev/SteerDev.app
REPO=/private/var/tmp/steer-dev/ho-test
OUT_ROOT=/var/tmp/steer-dev/e2e
PY=/usr/bin/python3
[ -x "$PY" ] || PY=$(command -v python3)

# ---------- registry ----------
IDS=(); TIERS=(); TITLES=(); FNS=()
reg() { IDS+=("$1"); TIERS+=("$2"); TITLES+=("$3"); FNS+=("$4"); }

# ---------- options ----------
ALLOW_RW=0; ALLOW_AGENT=0; ALLOW_CRASH=0; LIST=0; ONLY=""; KEEP=0; OUT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --list) LIST=1 ;;
    --only) ONLY="$2"; shift ;;
    --rw) ALLOW_RW=1 ;;
    --agents) ALLOW_RW=1; ALLOW_AGENT=1 ;;
    --crash) ALLOW_RW=1; ALLOW_AGENT=1; ALLOW_CRASH=1 ;;
    --all) ALLOW_RW=1; ALLOW_AGENT=1; ALLOW_CRASH=1 ;;
    --keep) KEEP=1 ;;
    --out) OUT="$2"; shift ;;
    -h|--help) sed -n '2,30p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

die() { echo "steer-e2e: $*" >&2; exit 3; }
py() { "$PY" -I -c "$@"; }

# ---------- safety ----------
guard_env() {
  [ "${HC_SESSION:-}" = "$EXPECT_SESSION" ] || die "HC_SESSION must be $EXPECT_SESSION (is '${HC_SESSION:-}')"
  [ "${STEER_HOME:-}" = "$EXPECT_HOME" ] || die "STEER_HOME must be $EXPECT_HOME (is '${STEER_HOME:-}')"
  STEER="$STEER_HOME/bin/steer"
  [ -x "$STEER" ] || die "missing shim $STEER (start SteerDev.app once)"
  grep -q "STEER_HOME='$EXPECT_HOME'" "$STEER" || die "shim $STEER does not point at $EXPECT_HOME"
  grep -q "SteerDev.app" "$STEER" || die "shim $STEER does not run SteerDev.app"
  export HC_SESSION STEER_HOME
}

# Every hc call: never the default session.
hcx() {
  local a
  for a in "$@"; do
    case "$a" in *"/default/"*|*default.holder*|"--session=default") die "refusing hc argument naming the default session: $a" ;; esac
  done
  HC_SESSION="$EXPECT_SESSION" command hc "$@"
}

# The steer-dev holder pid, checked against its command line twice.
steer_dev_holder_pid() {
  local pid cmd
  pid=$(hcx server status --json 2>/dev/null | py 'import json,sys; print(json.load(sys.stdin).get("holder",{}).get("pid",""))')
  [ -n "$pid" ] || return 1
  cmd=$(ps -o command= -p "$pid" 2>/dev/null)
  case "$cmd" in *"/default/"*) return 1 ;; esac
  echo "$cmd" | grep -Eq 'herdr-core hold --socket .*/steer-dev/steer-dev\.holder' || return 1
  echo "$pid"
}

# ---------- results ----------
T_STATUS=PASS; T_EVID=""; LOG=/dev/null
ok()   { T_EVID="${T_EVID:+$T_EVID; }$*"; echo "ok: $*" >>"$LOG"; }
bad()  { T_STATUS=FAIL; T_EVID="${T_EVID:+$T_EVID; }FAIL: $*"; echo "FAIL: $*" >>"$LOG"; }
warn() { [ "$T_STATUS" = PASS ] && T_STATUS=WARN; T_EVID="${T_EVID:+$T_EVID; }WARN: $*"; echo "WARN: $*" >>"$LOG"; }
note() { echo "$*" >>"$LOG"; }
skipme() { T_STATUS="SKIP($1)"; T_EVID="$2"; }

# ---------- state helpers ----------
sdo() { echo "+ steer do $*" >>"$LOG"; "$STEER" do "$@" >>"$LOG" 2>&1; }

live_terms() { hcx ls --json 2>/dev/null | py 'import json,sys; [print(t["address"]) for t in json.load(sys.stdin).get("terminals",[])]' | sort; }

term_json() { hcx get "$1" --json 2>/dev/null; }

# foreground field: name | argv (JSON) | pid ; "shell" when the shell has it
fg() {
  term_json "$1" | py '
import json,sys
want=sys.argv[1]
try: d=json.load(sys.stdin)
except Exception: print(""); sys.exit()
f=d.get("foreground")
shells={"zsh","bash","fish","sh","dash"}
if want=="at_shell":
    print("yes" if (not f or (f.get("name","").lstrip("-") in shells)) else "no")
elif want=="argv": print(json.dumps((f or {}).get("argv",[]),ensure_ascii=False))
elif want=="pid": print((f or {}).get("pid",""))
elif want=="tpid": print(d.get("pid",""))
elif want=="parent": print(d.get("parent") or "")
elif want=="cwd": print(d.get("cwd") or "")
elif want=="state": print(d.get("state") or "")
elif want=="labels": print(json.dumps(d.get("labels",{}),ensure_ascii=False))
else: print((f or {}).get("name",""))
' "${2:-name}"
}

wait_until() { # timeout_s cmd...  (polls every 0.5 s; the harness, not a person, waits)
  local t=$(( $1 * 2 )); shift
  while [ $t -gt 0 ]; do "$@" && return 0; sleep 0.5; t=$((t-1)); done
  return 1
}
is_at_shell() { [ "$(fg "$1" at_shell)" = yes ]; }
not_at_shell() { [ "$(fg "$1" at_shell)" = no ]; }

new_term() { # before_file timeout -> prints the first new live terminal
  local i=$(( $2 * 2 )) n
  while [ $i -gt 0 ]; do
    n=$(live_terms | comm -13 "$1" - | head -1)
    [ -n "$n" ] && { echo "$n"; return 0; }
    sleep 0.5; i=$((i-1))
  done
  return 1
}

# tab / space / pane of a terminal, from steer ls
where_of() { # terminal field(tab|space|pane)
  "$STEER" ls 2>/dev/null | py '
import json,sys
t,want=sys.argv[1],sys.argv[2]
d=json.load(sys.stdin)
for s in d.get("spaces",[]):
    for tab in s.get("tabs",[]):
        for x in tab.get("terminals",[]):
            subs=[y.get("terminal") if isinstance(y,dict) else y for y in x.get("sub_agents",[])]
            if x.get("terminal")==t or t in subs:
                print({"tab":tab["id"],"space":s["id"],"pane":x.get("pane","")}[want]); sys.exit()
' "$1" "$2"
}

focus_term() {
  local sp tb pn
  sp=$(where_of "$1" space); tb=$(where_of "$1" tab); pn=$(where_of "$1" pane)
  [ -n "$sp" ] && sdo space.select --id "$sp"
  [ -n "$tb" ] && sdo tab.select --id "$tb"
  [ -n "$pn" ] && sdo terminal.show --terminal "$1" --pane "$pn"
  sleep 0.5
}

close_overlays() {
  local ids id
  ids=$("$STEER" status 2>/dev/null | py '
import json,sys
o=json.load(sys.stdin).get("overlays",[])
items=o.items() if isinstance(o,dict) else enumerate(o)
for k,v in items:
    if isinstance(v,dict): print(v.get("id",k))
    elif v is not None: print(v if isinstance(o,list) else k)')
  for id in $ids; do sdo overlay.close --id "$id"; done
}

created() { echo "$1" >>"$CREATED"; }
created_wt() { echo "$1" >>"$CREATED_WT"; }

# A plain login shell terminal in the test repo (not in a tab), for CLI-level tests.
shell_term() { # name [cwd]
  local out t
  out=$(hcx run --bg --no-parent --name "$1" --cwd "${2:-$REPO}" --json -- /bin/zsh -l 2>>"$LOG")
  t=$(echo "$out" | py 'import json,sys,re
s=sys.stdin.read()
try: print(json.loads(s).get("address",""))
except Exception:
    m=re.search(r"\bt\d+[a-z]?\b",s); print(m.group(0) if m else "")')
  [ -n "$t" ] || return 1
  created "$t"
  wait_until 15 is_at_shell "$t" || return 1
  sleep 1
  echo "$t"
}

segs() { cat "$STEER_HOME/sessions/$(echo "$1" | tr / _)/segments.json" 2>/dev/null || echo "[]"; }
seg_count() { segs "$1" | py 'import json,sys; print(len(json.load(sys.stdin)))'; }

# ---------- settings backup / restore ----------
backup_settings() {
  mkdir -p "$RUN/backup"
  for f in steer.json settings.json; do
    if [ -f "$STEER_HOME/$f" ]; then cp -p "$STEER_HOME/$f" "$RUN/backup/$f"; else : >"$RUN/backup/$f.absent"; fi
  done
}
restore_settings() {
  for f in steer.json settings.json; do
    if [ -f "$RUN/backup/$f.absent" ]; then
      [ -f "$STEER_HOME/$f" ] && { rm -f "$STEER_HOME/$f"; echo "restored: removed $f"; }
    elif [ -f "$RUN/backup/$f" ] && ! cmp -s "$RUN/backup/$f" "$STEER_HOME/$f"; then
      cp -p "$RUN/backup/$f" "$STEER_HOME/$f.e2e-restore" && mv -f "$STEER_HOME/$f.e2e-restore" "$STEER_HOME/$f"
      echo "restored: $f"
    fi
  done
}

# key.path=json on steer.json or settings.json, keeping every other key
json_set() { # file(steer|prefs) path json
  local f="$STEER_HOME/steer.json"; [ "$1" = prefs ] && f="$STEER_HOME/settings.json"
  py '
import json,sys,os
f,path,val=sys.argv[1],sys.argv[2],sys.argv[3]
try: o=json.load(open(f))
except Exception: o={}
v=json.loads(val); keys=path.split("."); cur=o
for k in keys[:-1]:
    if not isinstance(cur.get(k),dict): cur[k]={}
    cur=cur[k]
if v is None: cur.pop(keys[-1],None)
else: cur[keys[-1]]=v
tmp=f+".e2e-tmp"; open(tmp,"w").write(json.dumps(o,indent=2,ensure_ascii=False)+"\n"); os.replace(tmp,f)
' "$f" "$2" "$3"
}
json_get() { # file path
  local f="$STEER_HOME/steer.json"; [ "$1" = prefs ] && f="$STEER_HOME/settings.json"
  py '
import json,sys
try: o=json.load(open(sys.argv[1]))
except Exception: print("<unreadable>"); sys.exit()
for k in sys.argv[2].split("."):
    o=o.get(k) if isinstance(o,dict) else None
print(json.dumps(o,ensure_ascii=False))' "$f" "$2"
}

# ---------- fake CLIs (record argv, then idle; ctrl+c ends them) ----------
FAKE_DIR=$OUT_ROOT/fake
FAKE_REC=$FAKE_DIR/argv.jsonl
make_fakes() {
  mkdir -p "$FAKE_DIR/bin"
  local n
  for n in claude codex droid devin; do
    cat >"$FAKE_DIR/bin/fake-$n" <<EOF
#!/bin/sh
"$PY" -I -c 'import json,os,sys; open(sys.argv[1],"a").write(json.dumps({"cli":sys.argv[2],"terminal":os.environ.get("HC_TERMINAL_ID"),"cwd":os.getcwd(),"argv":sys.argv[3:]},ensure_ascii=False)+"\n")' "$FAKE_REC" $n "\$@"
echo "fake-$n ready"
exec sleep 3600
EOF
    chmod +x "$FAKE_DIR/bin/fake-$n"
  done
}
use_fakes() {
  make_fakes
  local n
  for n in claude codex droid devin; do json_set steer "agents.$n.path" "\"$FAKE_DIR/bin/fake-$n\""; done
}
# last recorded argv (JSON array) of a fake in a terminal
fake_argv() { # terminal [cli]
  [ -f "$FAKE_REC" ] || { echo ""; return; }
  py '
import json,sys
t,cli=sys.argv[2],sys.argv[3]
last=""
for l in open(sys.argv[1]):
    try: r=json.loads(l)
    except Exception: continue
    if r.get("terminal")==t and (not cli or r.get("cli")==cli): last=json.dumps(r["argv"],ensure_ascii=False)
print(last)' "$FAKE_REC" "$1" "${2:-}"
}
has_fake() { [ -n "$(fake_argv "$1" "$2")" ]; }

# Start a session through the launch card (steer do), print the new terminal.
card_launch() { # agent folder task worktree(0|1)
  local before="$RUN/before.$$" t
  live_terms >"$before"
  sdo steer-sidebar.launch; sleep 1.5   # the card reads agents.default asynchronously
  sdo "steer-launch.agent:$1"
  sdo "steer-launch.folder:$2"
  [ -n "$3" ] && sdo "steer-launch.task:$3"
  [ "$4" = 1 ] && sdo steer-launch.worktree
  sleep 0.3
  sdo steer-launch.go
  t=$(new_term "$before" 25) || { close_overlays; return 1; }
  created "$t"
  echo "$t"
}

cleanup() {
  local t tb wt
  if [ "$KEEP" = 0 ] && [ -s "$CREATED" ]; then
    for t in $(sort -u "$CREATED"); do
      case "$t" in *"/"*) continue ;; esac
      tb=$(where_of "$t" tab)
      hcx kill "$t" >/dev/null 2>&1
      [ -n "$tb" ] && "$STEER" do tab.close --id "$tb" --confirmed true >/dev/null 2>&1
      hcx rm "$t" >/dev/null 2>&1
      echo "cleaned terminal $t"
    done
  fi
  if [ "$KEEP" = 0 ] && [ -s "$CREATED_WT" ]; then
    for wt in $(sort -u "$CREATED_WT"); do
      case "$wt" in "$REPO/.worktrees/"*) ;; *) continue ;; esac
      br=$(git -C "$wt" rev-parse --abbrev-ref HEAD 2>/dev/null)
      git -C "$REPO" worktree remove --force "$wt" >/dev/null 2>&1
      case "$br" in steer/*) git -C "$REPO" branch -D "$br" >/dev/null 2>&1 ;; esac
      echo "removed worktree $wt"
    done
  fi
  rm -rf "$STEER_HOME/sessions/t-e2e-"* "$STEER_HOME/run/status/t-e2e-"* 2>/dev/null
  restore_settings
}

# =====================================================================
# Scenarios
# =====================================================================

# ---- E: environment, global configs ----
t_E01() {
  ok "HC_SESSION=$HC_SESSION STEER_HOME=$STEER_HOME"
  local sock
  sock=$(hcx server status --json 2>/dev/null | py 'import json,sys; d=json.load(sys.stdin); print(d.get("holder",{}).get("pid",""), d.get("live",""))')
  [ -n "$sock" ] && ok "steer-dev core holder pid/live: $sock" || bad "hc server status failed for steer-dev"
  local hp; hp=$(steer_dev_holder_pid) && ok "holder $hp runs .../steer-dev/steer-dev.holder" || bad "holder command line not the steer-dev one"
  "$STEER" status >/dev/null 2>&1 && ok "SteerDev window answers steer status" || bad "steer status: no SteerDev window"
  pgrep -f 'SteerDev.app/Contents/MacOS/SteerDev' >/dev/null && ok "SteerDev process running" || bad "SteerDev not running"
}

GLOBAL_FILES="$HOME/.claude/settings.json $HOME/.claude.json $HOME/.codex/config.toml $HOME/.factory/settings.json $HOME/.config/devin/config.json $HOME/.gemini/antigravity-cli/settings.json $HOME/.gemini/config/config.json $HOME/.gemini/config/hooks.json $HOME/.zshrc $HOME/.config/herdr-core/config.toml $HOME/.config/herdr-app/settings.json $HOME/.config/herdr-app/keys.json"
global_snapshot() { # -> lines: path mtime size sha markers
  local f
  for f in $GLOBAL_FILES; do
    if [ -f "$f" ]; then
      printf '%s\t%s\t%s\t%s\t%s\n' "$f" "$(stat -f %m "$f")" "$(stat -f %z "$f")" "$(shasum -a 256 "$f" | cut -c1-16)" \
        "$(grep -Eci 'statusline|status_line|steer|append-system-prompt' "$f" 2>/dev/null)"
    else
      printf '%s\tabsent\t-\t-\t-\n' "$f"
    fi
  done
  [ -e "$HOME/.config/herdr-app/steer.json" ] && printf '%s\tPRESENT\t-\t-\t-\n' "$HOME/.config/herdr-app/steer.json"
}
t_E03() {
  mkdir -p "$OUT_ROOT"
  global_snapshot >"$OUT_ROOT/global-baseline.tsv"
  cp "$OUT_ROOT/global-baseline.tsv" "$RUN/global-baseline.tsv"
  ok "baseline of $(wc -l <"$OUT_ROOT/global-baseline.tsv" | tr -d ' ') files -> $OUT_ROOT/global-baseline.tsv (sha/mtime/marker counts only, no contents)"
}
t_E04() {
  [ -f "$OUT_ROOT/global-baseline.tsv" ] || { warn "no baseline; run E03 before the batch"; return; }
  global_snapshot >"$RUN/global-now.tsv"
  local line f m0 z0 h0 k0 m1 z1 h1 k1
  while IFS="$(printf '\t')" read -r f m0 z0 h0 k0; do
    line=$(grep -F "$f$(printf '\t')" "$RUN/global-now.tsv" | head -1)
    m1=$(echo "$line" | cut -f2); h1=$(echo "$line" | cut -f4); k1=$(echo "$line" | cut -f5)
    if [ "$h0" = "$h1" ]; then continue; fi
    if [ "$k0" != "$k1" ]; then bad "$f changed and its statusLine/steer marker count went $k0 -> $k1"
    else warn "$f changed (mtime $m0 -> $m1) without Steer markers: check it was the CLI itself"; fi
  done <"$OUT_ROOT/global-baseline.tsv"
  grep -q PRESENT "$RUN/global-now.tsv" && bad "~/.config/herdr-app/steer.json exists: Steer wrote into the user's Herdr home"
  [ "$T_STATUS" = PASS ] && ok "all $(wc -l <"$RUN/global-now.tsv" | tr -d ' ') global files identical to baseline"
}

# ---- L: launch ----
LAUNCH_CLIS="claude codex droid devin"
t_L01() {   # fake CLIs, no task: per-session injection
  use_fakes
  local a t argv
  for a in $LAUNCH_CLIS; do
    t=$(card_launch "$a" "$REPO" "" 0) || { bad "$a: launch card made no terminal"; continue; }
    wait_until 15 has_fake "$t" "$a" || { bad "$a ($t): fake CLI never started"; continue; }
    argv=$(fake_argv "$t" "$a"); note "$a $t argv: $argv"
    py '
import json,sys
a,argv=sys.argv[1],json.loads(sys.argv[2])
j=" ".join(argv)
checks={"claude":["statusLine" in j and "statusline claude" in j,"--append-system-prompt" in argv,"--session-id" in argv],
        "droid":["--settings" in argv and "droid-statusline.json" in j,"--append-system-prompt" in argv],
        "codex":["tui.status_line" in j and "model-with-reasoning" in j],
        "devin":["statusline" not in j]}[a]
sys.exit(0 if all(checks) else 1)' "$a" "$argv" && ok "$a $t: statusline/rules injected for this session only" || bad "$a $t: injection missing: $argv"
    [ "$(fg "$t" cwd)" = "$REPO" ] || warn "$a $t: cwd $(fg "$t" cwd)"
  done
}

task_is_passed() { # argv_json agent task -> 0 if the task reaches the CLI verbatim
  py '
import json,sys
argv,a,task=json.loads(sys.argv[1]),sys.argv[2],sys.argv[3]
last=argv[-1] if argv else ""
ok = last==task or last.endswith("\n\n---\n\n"+task)
sys.exit(0 if ok else 1)' "$1" "$2" "$3"
}
t_L02() {   # with a plain task
  use_fakes
  local a t task="补齐 README 的安装说明"
  for a in $LAUNCH_CLIS; do
    t=$(card_launch "$a" "$REPO" "$task" 0) || { bad "$a: no terminal"; continue; }
    wait_until 15 has_fake "$t" "$a" || { bad "$a $t: fake never started"; continue; }
    task_is_passed "$(fake_argv "$t" "$a")" "$a" "$task" && ok "$a $t: task verbatim as the last argument" || bad "$a $t: task not verbatim: $(fake_argv "$t" "$a")"
    local name; name=$(where_of "$t" tab); [ -n "$name" ] && ok "$a $t in tab $name"
  done
}
t_L03() {   # special characters through the card
  use_fakes
  local marker="/tmp/steer-e2e-pwned.$$" a t task
  rm -f "$marker"
  task="修复 \"引号\" 和 'single' \$(touch $marker) \`touch $marker\` ; echo hi && 表情 🚀 % \\ 结尾"
  for a in claude codex droid devin; do
    t=$(card_launch "$a" "$REPO" "$task" 0) || { bad "$a: no terminal"; continue; }
    wait_until 15 has_fake "$t" "$a" || { bad "$a $t: fake never started"; continue; }
    task_is_passed "$(fake_argv "$t" "$a")" "$a" "$task" && ok "$a $t: special-char task verbatim" || bad "$a $t: mangled: $(fake_argv "$t" "$a")"
  done
  [ -e "$marker" ] && bad "command substitution in the task ran ($marker exists)" || ok "no command substitution executed"
  rm -f "$marker"
}
t_L04() {   # newline task via steer run --task and --task-file
  use_fakes
  local t f="$RUN/task-multiline.txt"
  printf '第一行：修复登录\n第二行：补测试 🚀\n"三" $(whoami)\n' >"$f"
  t=$(shell_term e2e-l04) || { bad "no shell terminal"; return; }
  hcx send "$t" "$STEER run claude --task-file '$f'" >/dev/null
  wait_until 15 has_fake "$t" claude || { bad "task-file launch did not start"; return; }
  py '
import json,sys
argv=json.loads(sys.argv[1])
want=open(sys.argv[2],"r",encoding="utf-8").read()
sys.exit(0 if argv and argv[-1]==want else 1)' "$(fake_argv "$t" claude)" "$f" \
    && ok "--task-file multi-line verbatim" || bad "--task-file mangled: $(fake_argv "$t" claude)"
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"
  hcx send "$t" "$STEER run codex --task \$'a\\nb 中文'" >/dev/null
  sleep 2
  task_is_passed "$(fake_argv "$t" codex)" codex "$(printf 'a\nb 中文')" && ok "--task with newline verbatim" || bad "--task newline mangled: $(fake_argv "$t" codex)"
}
t_L05() {   # task starting with "-"
  use_fakes
  local a t task="-n 只列出文件，不要修改"
  for a in claude codex droid devin; do
    t=$(card_launch "$a" "$REPO" "$task" 0) || { bad "$a: no terminal"; continue; }
    wait_until 15 has_fake "$t" "$a" || { bad "$a $t: fake never started"; continue; }
    py '
import json,sys
argv,task=json.loads(sys.argv[1]),sys.argv[2]
i=len(argv)-1
last=argv[i] if argv else ""
safe = (i>0 and argv[i-1] in ("--","--prompt-interactive","-p","--task")) or not last.startswith("-")
sys.exit(0 if safe and last.endswith(task) else 1)' "$(fake_argv "$t" "$a")" "$task" \
      && ok "$a $t: leading-dash task cannot be read as an option" \
      || bad "$a $t: task starting with '-' is a bare positional (CLI will parse it as a flag): $(fake_argv "$t" "$a" | cut -c1-200)"
  done
}
t_L06() {   # new worktree from the card
  use_fakes
  local t cwd br
  t=$(card_launch droid "$REPO" "worktree 测试" 1) || { bad "no terminal"; return; }
  wait_until 15 has_fake "$t" droid || { bad "$t: fake never started"; return; }
  cwd=$(fg "$t" cwd)
  case "$cwd" in "$REPO/.worktrees/steer-"*) ok "$t cwd $cwd"; created_wt "$cwd" ;; *) bad "$t cwd not a new worktree: $cwd" ;; esac
  br=$(git -C "$cwd" rev-parse --abbrev-ref HEAD 2>/dev/null)
  case "$br" in steer/*) ok "branch $br" ;; *) bad "branch '$br'" ;; esac
  grep -qx '/.worktrees/' "$REPO/.git/info/exclude" && ok ".git/info/exclude has /.worktrees/" || bad "exclude entry missing"
  git -C "$REPO" diff --quiet -- .gitignore 2>/dev/null && ok ".gitignore untouched" || bad ".gitignore modified"
}
t_L07() {   # worktree in a non-git folder: error, no terminal
  use_fakes
  local d="/private/var/tmp/steer-dev/e2e-nogit" before="$RUN/before.l07" n
  mkdir -p "$d"; live_terms >"$before"
  sdo steer-sidebar.launch; sleep 1.5
  sdo steer-launch.agent:droid; sdo "steer-launch.folder:$d"; sdo steer-launch.worktree; sdo steer-launch.go
  sleep 3
  "$STEER" shot "$RUN/L07-error.png" >/dev/null 2>&1 && ok "screenshot $RUN/L07-error.png (expect 「这个文件夹不是 git 仓库，不能新建 worktree」)"
  n=$(live_terms | comm -13 "$before" - | head -1)
  [ -z "$n" ] && ok "no terminal started" || { bad "a terminal started: $n"; created "$n"; }
  close_overlays
}
t_L11() {   # --child: no rules
  use_fakes
  local t
  t=$(shell_term e2e-l11) || { bad "no shell terminal"; return; }
  hcx send "$t" "$STEER run claude --child --task 子任务" >/dev/null
  wait_until 15 has_fake "$t" claude || { bad "child did not start"; return; }
  fake_argv "$t" claude | grep -q 'append-system-prompt' && bad "child got orchestration rules" || ok "child has no rules"
  fake_argv "$t" claude | grep -q 'statusline claude' && ok "child still has the status line" || bad "child lacks status line"
}
t_L12() {   # per-agent model / effort / args from steer.json
  use_fakes
  json_set steer agents.claude.model '"e2e-model"'; json_set steer agents.claude.effort '"low"'; json_set steer agents.claude.args '"--e2e-flag x"'
  json_set steer agents.codex.model '"e2e-cx"'; json_set steer agents.codex.effort '"high"'
  local t a
  t=$(shell_term e2e-l12) || { bad "no shell terminal"; return; }
  hcx send "$t" "$STEER run claude" >/dev/null; wait_until 15 has_fake "$t" claude
  a=$(fake_argv "$t" claude)
  echo "$a" | py 'import json,sys; a=json.load(sys.stdin); w=list(zip(a,a[1:])); sys.exit(0 if ("--model","e2e-model") in w and ("--effort","low") in w and ("--e2e-flag","x") in w else 1)' \
    && ok "claude: --model/--effort/extra args applied" || bad "claude args: $a"
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"
  hcx send "$t" "$STEER run codex" >/dev/null; sleep 2
  a=$(fake_argv "$t" codex)
  echo "$a" | grep -q '"-m", "e2e-cx"' && echo "$a" | grep -q 'model_reasoning_effort=\\"high\\"' && ok "codex: -m and reasoning effort applied" || bad "codex args: $a"
}
t_L13() {   # agy refuses without the PinGate shim (HOME without it, outside any terminal)
  local fh="$RUN/fakehome" out code
  mkdir -p "$fh"
  out=$(env -u HC_TERMINAL_ID HOME="$fh" "$STEER" run agy 2>&1); code=$?
  [ $code -ne 0 ] && echo "$out" | grep -q 'PinGate' && ok "refused (exit $code): $out" || bad "agy started or wrong error (exit $code): $out"
}
t_L14() {
  local out code
  out=$(env -u HC_TERMINAL_ID "$STEER" run gemini 2>&1); code=$?
  [ $code -ne 0 ] && echo "$out" | grep -q 'unknown agent' && ok "unknown agent refused: $out" || bad "exit $code: $out"
}
real_launch() { # agent task -> terminal; waits for the CLI to be in the foreground
  local t
  t=$(card_launch "$1" "$REPO" "$2" 0) || return 1
  wait_until 30 not_at_shell "$t"
  echo "$t"
}
t_L08() {   # real CLIs, no task
  local a t name
  for a in droid agy devin claude codex; do
    t=$(real_launch "$a" "") || { bad "$a: no terminal"; continue; }
    sleep 8
    name=$(fg "$t" name); note "$a $t foreground $name argv $(fg "$t" argv | cut -c1-300)"
    case "$a:$name" in droid:droid*|agy:*agy*|agy:*antigravity*|devin:devin*|claude:claude*|codex:codex*) ok "$a $t foreground $name" ;;
      *) bad "$a $t foreground '$name'"; hcx read "$t" --lines 40 >>"$LOG" 2>&1 ;; esac
    [ "$a" = agy ] && { fg "$t" argv | grep -q "$HOME/.local/bin/agy\|/opt/homebrew/bin/agy" && ok "agy via shim chain (see N01)"; }
    hcx read "$t" --lines 0 2>/dev/null | grep -Eqi 'trust|信任' && warn "$a $t: CLI asks to trust the folder (answer by hand, never 'always')"
  done
}
t_L09() {   # real CLIs, short task; claude/codex may be rate limited
  local a t out waited
  for a in droid agy devin claude codex; do
    t=$(real_launch "$a" "只回复两个字：收到") || { bad "$a: no terminal"; continue; }
    hcx wait "$t" --timeout 90 >/dev/null 2>&1
    out=$(hcx read "$t" --lines 200 2>/dev/null)
    # `hc wait` may return early before the final reply flushes; poll briefly if still running.
    waited=0
    while ! echo "$out" | grep -q '收到' && ! echo "$out" | grep -Eqi '429|rate.?limit|too many requests|theme' && [ "$waited" -lt 30 ]; do
      sleep 2; waited=$((waited + 2))
      out=$(hcx read "$t" --lines 200 2>/dev/null)
    done
    if echo "$out" | grep -q '收到'; then ok "$a $t replied"
    elif echo "$out" | grep -Eqi '429|rate.?limit|too many requests'; then warn "$a $t: gateway 429 (launch fine, reply blocked)"
    elif [ "$a" = devin ] && echo "$out" | grep -qi 'theme'; then warn "devin $t: waiting on its theme question (manual, never 'don't ask again')"
    else bad "$a $t: no reply"; echo "$out" | tail -30 >>"$LOG"; fi
  done
}
t_L10() {   # real CLIs accept a leading-dash task
  local a t out
  for a in droid claude codex devin agy; do
    t=$(real_launch "$a" "-n 只回复：收到") || { bad "$a: no terminal"; continue; }
    sleep 10
    out=$(hcx read "$t" --lines 80 2>/dev/null)
    if is_at_shell "$t" || echo "$out" | grep -Eqi 'unknown option|unexpected argument|unrecognized option|unknown flag|invalid option'; then bad "$a $t: CLI rejected the task as an option"; echo "$out" | tail -20 >>"$LOG"
    else ok "$a $t still running with the task"; fi
  done
}

# ---- S: status line ----
sl() { env -u HC_TERMINAL_ID "$STEER" statusline "$1" | sed $'s/\x1b\\[[0-9;]*m//g'; }
t_S01() {
  local got
  got=$(echo '{"model":{"display_name":"Opus 5.5"},"effort":{"level":"high"},"context_window":{"used_percentage":43.2},"rate_limits":{"five_hour":{"used_percentage":28},"seven_day":{"used_percentage":59}}}' | sl claude)
  [ "$got" = "Opus 5.5 · high │ Context 43% │ 5h 72% · 7d 41%" ] && ok "claude: $got" || bad "claude: '$got'"
  got=$(echo '{"model":{"id":"Gemini 4 Neon (High)","display_name":"Gemini 4 Neon (High)","effort":"high"},"context_window":{"used_percentage":34},"quota":{"gemini-5h":{"remaining_fraction":0.19},"gemini-weekly":{"remaining_fraction":0.8}}}' | sl agy)
  [ "$got" = "Gemini 4 Neon · high │ Context 34% │ 5h 19% · 7d 80%" ] && ok "agy: $got" || bad "agy: '$got'"
  got=$(echo '{"model":{"display_name":"Opus 5.5","reasoning_effort":"medium"},"context":{"percentage":2,"token_limit":400000}}' | sl droid)
  [ "$got" = "Opus 5.5 · medium │ Context 2%" ] && ok "droid: $got" || bad "droid: '$got'"
  got=$(echo '{}' | sl droid); [ -z "$got" ] && ok "empty JSON -> empty line" || bad "empty JSON -> '$got'"
  got=$(echo 'not json' | sl claude); [ -z "$got" ] && ok "garbage stdin -> empty line, no crash" || bad "garbage -> '$got'"
  got=$(echo '{"model":{"display_name":"M"},"context_window":{"used_percentage":250}}' | sl claude)
  [ "$got" = "M │ Context 100%" ] && ok "context clamped: $got" || bad "clamp: '$got'"
}
EMAIL_RE='[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'
t_S02() {
  local a got
  for a in claude agy droid; do
    got=$(echo '{"model":{"display_name":"Signed in as e2e.user@example.com"},"user":{"email":"e2e.user@example.com"},"account":"e2e.user@example.com","context_window":{"used_percentage":5}}' | sl "$a")
    echo "$got" | grep -Eq "$EMAIL_RE" && bad "$a shows an email: $got" || ok "$a: no email in '$got'"
  done
}
t_S03() {
  local d="$STEER_HOME/run/status" f bad_keys n=0
  [ -d "$d" ] || { warn "no run/status yet"; return; }
  for f in "$d"/*.json; do
    [ -f "$f" ] || continue; n=$((n+1))
    grep -Eq "$EMAIL_RE" "$f" && bad "email in $(basename "$f")"
    case "$f" in *.raw.json) continue ;; esac
    bad_keys=$(py 'import json,sys
try: d=json.load(open(sys.argv[1]))
except Exception: print("<invalid json>"); sys.exit()
allowed={"agent","model","state","context_used","context_size","quota","cwd","at"}
print(" ".join(sorted(set(d)-allowed)))' "$f")
    [ -n "$bad_keys" ] && bad "$(basename "$f") has unexpected keys: $bad_keys"
  done
  [ "$T_STATUS" = PASS ] && ok "$n status files: no emails, only allowed keys"
}
t_S06() {   # the files statusline writes for a terminal
  local t=t-e2e-s06 f="$STEER_HOME/run/status/t-e2e-s06"
  echo '{"session_id":"s-1","model":{"display_name":"M","effort":"low"},"user":{"email":"x.y@example.org"},"note":"by x.y@example.org","context_window":{"used_percentage":7}}' \
    | HC_TERMINAL_ID=$t "$STEER" statusline claude >/dev/null
  [ -f "$f.json" ] && ok "wrote $f.json" || { bad "no $f.json"; return; }
  grep -Eq "$EMAIL_RE" "$f.json" "$f.raw.json" && bad "email persisted" || ok "no email in .json/.raw.json"
  grep -q '"context_used":7' "$f.json" && ok "context_used recorded" || bad "context_used missing: $(cat "$f.json")"
  rm -f "$f.json" "$f.raw.json"
}
t_S04() {   # live status lines on screen (needs running real agents)
  local t name screen n=0
  for t in $(live_terms); do
    name=$(fg "$t" name); screen=$(hcx read "$t" --lines 0 2>/dev/null)
    case "$name" in
      claude*|droid*|*agy*|*antigravity*)
        n=$((n+1))
        echo "$screen" | grep -Eq '(○ 空闲|● 运行中|✓ 已完成|◆ 待确认)' && ok "$t ($name): unified status line" || bad "$t ($name): no unified status line on screen"
        echo "$screen" | grep -Eq "$EMAIL_RE" && bad "$t: email on screen" ;;
      codex*) n=$((n+1)); echo "$screen" | grep -Eqi 'context|5h|weekly' && ok "$t codex built-in items" || warn "$t codex: status items not seen" ;;
      devin*) n=$((n+1)); echo "$screen" | grep -Eq 'Context [0-9]+%' && ok "$t devin native line" || warn "$t devin: native line not seen" ;;
    esac
  done
  [ $n -eq 0 ] && warn "no live agent terminals to check (run after L08)"
}

# ---- B: sidebar (data side) ----
t_B01() {   # every live terminal is in a tab or listed as a sub-agent
  local lst; lst=$("$STEER" ls 2>/dev/null)
  local missing; missing=$(live_terms | while read -r t; do echo "$lst" | grep -q "\"$t\"" || echo "$t"; done)
  if [ -n "$missing" ]; then
    for t in $missing; do
      [ -n "$(fg "$t" parent)" ] && warn "$t (child of $(fg "$t" parent)) not in steer ls" || note "$t has no tab (hc run --bg terminal)"
    done
  fi
  ok "steer ls covers $(live_terms | wc -l | tr -d ' ') live terminals (missing: ${missing:-none})"
}
t_B03() {   # children in steer ls match hc parents
  hcx ls --json 2>/dev/null >"$RUN/ls.json"
  "$STEER" ls >"$RUN/steer-ls.json" 2>/dev/null
  local out
  out=$(py '
import json,sys,subprocess,os
ls=json.load(open(sys.argv[1])); sl=json.load(open(sys.argv[2]))
subs={}
for s in sl.get("spaces",[]):
    for tab in s.get("tabs",[]):
        for x in tab.get("terminals",[]):
            subs[x["terminal"]]=[y.get("terminal") if isinstance(y,dict) else y for y in x.get("sub_agents",[])]
bad=[]
for t in ls.get("terminals",[]):
    p=t.get("parent")
    if p and p in subs and t["address"] not in subs[p]: bad.append(t["address"]+"<-"+p)
print(" ".join(bad))' "$RUN/ls.json" "$RUN/steer-ls.json")
  [ -z "$out" ] && ok "live children listed under their parents" || bad "children not under parent: $out"
}
t_B08() { "$STEER" shot "$RUN/B08-sidebar.png" >/dev/null 2>&1 && ok "screenshot $RUN/B08-sidebar.png for review" || bad "steer shot failed"; }

# ---- D: delegate ----
parent_fake() { # a fake main session in a tab, focused
  use_fakes
  local t; t=$(card_launch claude "$REPO" "父会话" 0) || return 1
  wait_until 15 has_fake "$t" claude || return 1
  focus_term "$t"; echo "$t"
}
children_of() { hcx ls --json 2>/dev/null | py 'import json,sys; [print(t["address"]) for t in json.load(sys.stdin)["terminals"] if t.get("parent")==sys.argv[1]]' "$1"; }
delegate() { # parent agent task writable(0|1)
  focus_term "$1"
  sdo steer-sidebar.delegate; sleep 1.5
  json_get steer collab.allowed >/dev/null
  sdo "steer-delegate.agent:$2"; sdo "steer-delegate.task:$3"
  [ "$4" = 1 ] && sdo steer-delegate.writable || sdo steer-delegate.readonly
  sleep 0.3; sdo steer-delegate.go; sleep 4
}
t_D01() {
  json_set steer collab.allowed '["codex","claude"]'; json_set steer collab.max 3
  local p c argv; p=$(parent_fake) || { bad "no parent session"; return; }
  delegate "$p" codex "列出仓库里的文件" 0
  c=$(children_of "$p" | head -1)
  [ -n "$c" ] && { ok "child $c under $p"; created "$c"; } || { bad "no child terminal"; close_overlays; return; }
  wait_until 15 has_fake "$c" codex
  argv=$(fake_argv "$c" codex); note "child argv $argv"
  echo "$argv" | grep -q '只读' && ok "read-only wording in task" || bad "no read-only wording"
  echo "$argv" | grep -q "hc send $p" && ok "report-back target $p in task" || bad "no 'hc send $p'"
  echo "$argv" | grep -q 'append-system-prompt\|先运行 hc --skill' && bad "child got main-session rules" || ok "no rules for the child"
  [ "$(fg "$c" cwd)" = "$REPO" ] && ok "child works in the parent's folder" || bad "child cwd $(fg "$c" cwd)"
}
t_D02() {
  json_set steer collab.allowed '["codex","claude"]'; json_set steer collab.max 3
  local p c cwd; p=$(parent_fake) || { bad "no parent session"; return; }
  delegate "$p" codex "在新文件里写 hello" 1
  c=$(children_of "$p" | head -1); [ -n "$c" ] && created "$c" || { bad "no child"; close_overlays; return; }
  cwd=$(fg "$c" cwd)
  case "$cwd" in "$REPO/.worktrees/codex-"*) ok "writable child in new worktree $cwd"; created_wt "$cwd" ;; *) bad "writable child cwd $cwd" ;; esac
  git -C "$cwd" rev-parse --abbrev-ref HEAD 2>/dev/null | grep -q '^steer/codex-' && ok "branch steer/codex-…" || bad "branch wrong"
}
t_D04() {   # max children
  json_set steer collab.allowed '["codex","claude"]'; json_set steer collab.max 1
  local p n; p=$(parent_fake) || { bad "no parent session"; return; }
  delegate "$p" codex "第一个" 0
  for c in $(children_of "$p"); do created "$c"; done
  delegate "$p" codex "第二个" 0
  "$STEER" shot "$RUN/D04-limit.png" >/dev/null 2>&1
  n=$(children_of "$p" | wc -l | tr -d ' ')
  for c in $(children_of "$p"); do created "$c"; done
  [ "$n" = 1 ] && ok "second delegation refused (children=1); see $RUN/D04-limit.png for 「已有 1 个子 Agent，协作规则最多 1 个」" || bad "children=$n with max 1"
  close_overlays
}
t_D05() {   # an agent outside collab.allowed cannot be picked
  json_set steer collab.allowed '["codex"]'; json_set steer collab.max 3
  local p c; p=$(parent_fake) || { bad "no parent session"; return; }
  delegate "$p" droid "不该是 droid" 0
  c=$(children_of "$p" | head -1); [ -n "$c" ] && created "$c"
  if [ -n "$c" ]; then wait_until 10 has_fake "$c" codex && ok "picked agent stayed codex" || bad "child is not codex: $(fake_argv "$c")"; else warn "no child started"; fi
}
t_D06() {   # real child reports back with hc send
  json_set steer collab.allowed '["droid","agy"]'; json_set steer collab.max 3
  local p c out
  p=$(real_launch droid "") || { bad "no parent"; return; }
  sleep 6
  delegate "$p" droid "回答 1+1 等于几" 0
  c=$(children_of "$p" | head -1); [ -n "$c" ] && created "$c" || { bad "no child"; return; }
  wait_until 180 sh -c "HC_SESSION=steer-dev hc read $p --lines 300 2>/dev/null | grep -q 'hc from'" && ok "parent $p received a <hc from=$c> report" || bad "no report reached $p"
}

# ---- H: handoff ----
fake_session() { # name agent [task] -> shell terminal running a fake agent via steer run
  local t; t=$(shell_term "$1") || return 1
  hcx send "$t" "$STEER run $2${3:+ --task '$3'}" >/dev/null
  wait_until 15 has_fake "$t" "$2" || return 1
  echo "$t"
}
t_H01() {
  use_fakes
  local t out n0 n1 argv
  t=$(fake_session e2e-h01 claude "第一段任务") || { bad "no fake session"; return; }
  n0=$(seg_count "$t")
  out=$("$STEER" handoff "$t" codex 2>&1); note "handoff: $out"
  wait_until 20 has_fake "$t" codex || { bad "receiver never started: $out"; return; }
  ok "same terminal $t now runs codex"
  n1=$(seg_count "$t"); [ "$n1" = $((n0+1)) ] && ok "segments $n0 -> $n1" || bad "segments $n0 -> $n1"
  segs "$t" | py 'import json,sys; s=json.load(sys.stdin); sys.exit(0 if s[-2].get("ended") and not s[-1].get("ended") and s[-1]["agent"]=="codex" else 1)' && ok "previous segment ended, new codex segment open" || bad "segment bookkeeping wrong"
  argv=$(fake_argv "$t" codex)
  echo "$argv" | grep -q '复述' && echo "$argv" | grep -q '等用户确认' && ok "prompt asks to restate and wait" || bad "prompt lacks restate/wait"
  echo "$argv" | grep -q "history-[0-9]*\.md" && ok "prompt points at an exported history file" || bad "no history path in prompt"
  local h; h=$(ls -t "$STEER_HOME/sessions/$t"/history-*.md 2>/dev/null | head -1)
  [ -n "$h" ] && grep -q '## 第 1 段 · Claude Code' "$h" && ok "history $h has segment 1 (Claude Code)" || bad "history file missing or without segment 1"
  echo "$out" | grep -q "\"terminal\":\"$t\"" && ok "steer handoff printed JSON for $t" || warn "handoff output: $out"
}
t_H02() {   # note with special characters
  use_fakes
  local t note marker="/tmp/steer-e2e-h02.$$" argv task
  rm -f "$marker"
  note="注意 \"引号\" 'single' \$(touch $marker) \`touch $marker\` 🚀 50% \\n 结尾"
  t=$(fake_session e2e-h02 droid) || { bad "no fake session"; return; }
  "$STEER" handoff "$t" claude --note "$note" >>"$LOG" 2>&1
  wait_until 20 has_fake "$t" claude || { bad "receiver never started"; return; }
  task="$STEER_HOME/sessions/$t/handoff-task.md"
  grep -qF "用户的补充说明：$note" "$task" && ok "note verbatim in handoff-task.md" || bad "note mangled in $task"
  argv=$(fake_argv "$t" claude)
  echo "$argv" | py 'import json,sys; a=json.load(sys.stdin); sys.exit(0 if sys.argv[1] in a[-1] else 1)' "$note" && ok "note verbatim in the receiver's task" || bad "note not verbatim in argv"
  [ -e "$marker" ] && bad "note executed a command" || ok "nothing executed"
  rm -f "$marker"
}
t_H03() {   # handoff card via steer do
  use_fakes
  local p n0
  p=$(card_launch claude "$REPO" "卡片交接源" 0) || { bad "no session"; return; }
  wait_until 15 has_fake "$p" claude
  n0=$(seg_count "$p")
  focus_term "$p"
  sdo steer-sidebar.handoff; sleep 3
  "$STEER" shot "$RUN/H03-card.png" >/dev/null 2>&1 && ok "card screenshot $RUN/H03-card.png"
  sdo steer-handoff.to:droid; sleep 0.5; sdo steer-handoff.go
  wait_until 30 has_fake "$p" droid && ok "$p handed to droid in the same terminal" || bad "card handoff did not start droid"
  [ "$(seg_count "$p")" = $((n0+1)) ] && ok "one new segment" || bad "segments $(seg_count "$p")"
  close_overlays
}
t_H04() {   # unknown / unavailable receiver must not end the current agent
  use_fakes
  local t out code
  t=$(fake_session e2e-h04 claude) || { bad "no fake session"; return; }
  out=$("$STEER" handoff "$t" nosuch 2>&1); code=$?
  sleep 3
  [ $code -ne 0 ] && ok "handoff exit $code: $out" || bad "handoff to 'nosuch' exited 0"
  not_at_shell "$t" && ok "original agent still running in $t" || bad "original agent was ended before the receiver was checked (session lost)"
}
t_H05() {   # children kept across a handoff
  json_set steer collab.allowed '["codex","claude"]'; json_set steer collab.max 3
  local p c
  p=$(parent_fake) || { bad "no parent"; return; }
  hcx run --bg --parent "$p" --name e2e-h05c --cwd "$REPO" -- sleep 600 >/dev/null 2>&1
  c=$(children_of "$p" | head -1); [ -n "$c" ] && created "$c" || { bad "no child"; return; }
  "$STEER" handoff "$p" codex >>"$LOG" 2>&1
  wait_until 20 has_fake "$p" codex || { bad "handoff failed"; return; }
  sleep 2
  [ "$(fg "$c" state)" = live ] && ok "child $c still live after handoff" || bad "child $c state $(fg "$c" state) (ended with the old agent)"
  [ "$(fg "$c" parent)" = "$p" ] && ok "child keeps parent $p" || bad "child parent now '$(fg "$c" parent)'"
}
t_H06() {   # handoff settings change the prompt
  use_fakes
  json_set steer handoff.restate false; json_set steer handoff.overflow '"recent"'
  local t argv
  t=$(fake_session e2e-h06 claude) || { bad "no fake session"; return; }
  "$STEER" handoff "$t" codex >>"$LOG" 2>&1
  wait_until 20 has_fake "$t" codex || { bad "handoff failed"; return; }
  argv=$(fake_argv "$t" codex)
  echo "$argv" | grep -q '直接继续未完成的事项' && ok "restate=false honoured" || bad "restate=false ignored"
  echo "$argv" | grep -q '只读最近的部分' && ok "overflow=recent honoured" || bad "overflow=recent ignored"
}
t_H07() {   # real: droid -> agy, restates and waits
  local t out head0
  head0=$(git -C "$REPO" rev-parse HEAD); git -C "$REPO" status --porcelain >"$RUN/h07-status0"
  t=$(real_launch droid "记住暗号：蓝鲸42。只回复：好") || { bad "no droid session"; return; }
  hcx wait "$t" --timeout 120 >/dev/null 2>&1
  "$STEER" handoff "$t" agy --note "复述时带上暗号" >>"$LOG" 2>&1 || { bad "steer handoff failed"; return; }
  wait_until 60 sh -c "HC_SESSION=steer-dev hc get $t --json | grep -q 'agy\|antigravity'" || { bad "agy did not start in $t"; return; }
  ok "agy started in the same terminal $t"
  sleep 20; hcx wait "$t" --timeout 300 >/dev/null 2>&1
  out=$(hcx read "$t" --lines 400 2>/dev/null)
  echo "$out" | grep -q '蓝鲸42' && ok "restatement contains the secret from segment 1" || bad "secret not restated"
  [ "$(git -C "$REPO" rev-parse HEAD)" = "$head0" ] && git -C "$REPO" status --porcelain | cmp -s - "$RUN/h07-status0" && ok "no repo changes: it waited for confirmation" || bad "repo changed before confirmation"
}

# ---- A: archive ----
t_A01() {
  local out
  out=$(py '
import json,os,sys,glob
root=sys.argv[1]; bad=[]; n=0
for f in glob.glob(os.path.join(root,"sessions","*","segments.json")):
    n+=1; t=f.split(os.sep)[-2]
    try: s=json.load(open(f))
    except Exception as e: bad.append(t+": invalid JSON"); continue
    if not isinstance(s,list): bad.append(t+": not a list"); continue
    for i,x in enumerate(s):
        if not x.get("agent") or not isinstance(x.get("started"),int): bad.append("%s#%d: no agent/started"%(t,i))
        e=x.get("ended")
        if e is not None and e < x.get("started",0): bad.append("%s#%d: ended<started"%(t,i))
        if e is None and i!=len(s)-1: bad.append("%s#%d: open segment not last"%(t,i))
        if i and s[i-1].get("started",0) > x.get("started",0): bad.append("%s#%d: out of order"%(t,i))
print(n); print("\n".join(bad))' "$STEER_HOME")
  local n; n=$(echo "$out" | head -1)
  local errs; errs=$(echo "$out" | tail -n +2)
  [ -z "$errs" ] && ok "$n segments.json files valid (ordered, one open at most, ended>=started)" || bad "$errs"
}
t_A02() {
  local d t res nseg nh
  for d in "$STEER_HOME"/sessions/t*; do
    [ -f "$d/segments.json" ] || continue
    t=$(basename "$d"); case "$t" in t-e2e-*) continue ;; esac
    res=$("$STEER" history "$t" --out "$RUN/history-$t.md" 2>&1) || { bad "$t: steer history failed: $res"; continue; }
    nseg=$(seg_count "$t"); nh=$(grep -c '^## 第 [0-9]* 段' "$RUN/history-$t.md")
    [ "$nseg" = "$nh" ] && ok "$t: $nh segments exported ($res)" || bad "$t: segments.json $nseg vs history $nh"
  done
}
t_A03() {   # several agents in one terminal
  use_fakes
  local t a
  t=$(shell_term e2e-a03) || { bad "no shell"; return; }
  for a in claude codex droid; do
    hcx send "$t" "$STEER run $a --task 段落-$a" >/dev/null
    wait_until 15 has_fake "$t" "$a" || bad "$a did not start"
    hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"
  done
  segs "$t" | py 'import json,sys; s=json.load(sys.stdin); a=[x["agent"] for x in s][-3:]; e=[x.get("ended") for x in s][-3:]
sys.exit(0 if a==["claude","codex","droid"] and e[0] and e[1] else 1)' && ok "3 segments claude/codex/droid, earlier ones ended" || bad "segments: $(segs "$t" | tr -d '\n' | cut -c1-300)"
  "$STEER" history "$t" --out "$RUN/A03-history.md" >>"$LOG" 2>&1
  [ "$(grep -c '^## 第 [0-9]* 段' "$RUN/A03-history.md")" = "$(seg_count "$t")" ] && ok "export lists every segment" || bad "export segment count wrong"
}
t_A05() {   # corrupt segments.json
  local d="$STEER_HOME/sessions/t-e2e-a05" out code
  mkdir -p "$d"; printf '{ not json ]' >"$d/segments.json"
  out=$("$STEER" history t-e2e-a05 --out "$RUN/A05.md" 2>&1); code=$?
  [ $code -eq 0 ] && grep -q '会话历史' "$RUN/A05.md" && ok "corrupt segments.json -> empty history, exit 0 ($out)" || bad "exit $code: $out"
  rm -rf "$d"
}

# ---- R: auto-resume ----
t_R01() {
  local d t l n=0
  for d in "$STEER_HOME"/sessions/t*; do
    t=$(basename "$d"); case "$t" in t-e2e-*) continue ;; esac
    [ "$(fg "$t" state)" = live ] || continue
    n=$((n+1)); l=$(fg "$t" labels)
    echo "$l" | grep -q '"revive.auto": "off"' && ok "$t revive.auto=off" || bad "$t lacks revive.auto=off: $l"
  done
  [ $n -eq 0 ] && warn "no live terminals with a Steer archive"
}
t_R02() {
  local t n
  for t in $(live_terms); do
    n=$(hcx read "$t" --lines 60 2>/dev/null | grep -c 'bin/steer run [a-z]* --resume')
    [ "$n" -gt 1 ] && bad "$t: $n resume lines in its last 60 lines" || note "$t: $n resume line(s)"
  done
  [ "$T_STATUS" = PASS ] && ok "no terminal shows a duplicated resume line"
}
t_R03() {   # a quit agent is not resumed
  use_fakes
  local t out
  t=$(fake_session e2e-r03 claude) || { bad "no fake session"; return; }
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"
  out=$("$STEER" resume "$t" 2>&1); note "$out"; sleep 3
  is_at_shell "$t" && ok "quit agent stays quit ($out)" || bad "quit agent was restarted"
  segs "$t" | py 'import json,sys; sys.exit(0 if json.load(sys.stdin)[-1].get("ended") else 1)' && ok "segment ended" || bad "segment still open"
}
lose_shell() { # make the open segment look lost: another shell pid, not resumed recently
  local f="$STEER_HOME/sessions/$1/segments.json"
  py 'import json,sys,os
f=sys.argv[1]; s=json.load(open(f)); s[-1]["shell"]=1; s[-1]["ended"]=None; s[-1].pop("resumed",None)
open(f+".t","w").write(json.dumps(s,indent=2)); os.replace(f+".t",f)' "$f"
}
t_R04() {   # a lost agent comes back on its own conversation, nothing sent
  use_fakes
  local t sid argv
  t=$(fake_session e2e-r04 claude) || { bad "no fake session"; return; }
  sid=$(segs "$t" | py 'import json,sys; print(json.load(sys.stdin)[-1].get("native") or "")')
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"
  : >"$RUN/r04.mark"; lose_shell "$t"
  "$STEER" resume "$t" >>"$LOG" 2>&1
  wait_until 40 sh -c "grep -q '\"terminal\": \"$t\".*--resume' '$FAKE_REC'" || { bad "not resumed"; return; }
  argv=$(fake_argv "$t" claude)
  echo "$argv" | grep -q "\"--resume\", \"$sid\"" && ok "resumed with --resume $sid" || bad "resume argv: $argv"
  echo "$argv" | grep -q 'append-system-prompt' && warn "rules re-sent on resume"
  echo "$argv" | py 'import json,sys; a=json.load(sys.stdin); sys.exit(0 if a[-1].startswith("-") or a[-2]=="--resume" else 1)' && ok "no task sent on resume" || bad "a message was sent on resume"
  [ "$(hcx read "$t" --lines 30 | grep -c 'run claude --resume')" -le 1 ] && ok "one resume line" || bad "duplicate resume lines"
}
t_R05() {   # auto_resume off
  use_fakes
  json_set steer archive.auto_resume false
  local t
  t=$(fake_session e2e-r05 claude) || { bad "no fake session"; return; }
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"; lose_shell "$t"
  "$STEER" resume --auto "$t" >>"$LOG" 2>&1; sleep 35   # also covers the sidebar's 30 s auto pass
  is_at_shell "$t" && ok "auto_resume=false: nothing restarted after 35 s" || bad "restarted although auto_resume=false"
}
t_R06() {   # no loop: a resume tried a moment ago is not retried
  use_fakes
  local t
  t=$(fake_session e2e-r06 claude) || { bad "no fake session"; return; }
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"; lose_shell "$t"
  "$STEER" resume "$t" >>"$LOG" 2>&1
  wait_until 20 not_at_shell "$t" || { bad "first resume failed"; return; }
  hcx keys "$t" ctrl+c >/dev/null; wait_until 10 is_at_shell "$t"
  py 'import json,sys,os
f=sys.argv[1]; s=json.load(open(f)); s[-1]["shell"]=1; s[-1]["ended"]=None
open(f+".t","w").write(json.dumps(s)); os.replace(f+".t",f)' "$STEER_HOME/sessions/$t/segments.json"
  "$STEER" resume "$t" >>"$LOG" 2>&1; sleep 4
  is_at_shell "$t" && ok "second resume within 120 s skipped" || bad "resumed again within 120 s (loop risk)"
}
t_R07() {   # crash: kill the steer-dev core holder with live agents
  json_set steer collab.allowed '["droid","agy"]'
  local td ta tq tc hp before ids t ok_n=0
  td=$(real_launch droid "只回复：好") || { bad "no droid"; return; }
  ta=$(real_launch agy "只回复：好") || { bad "no agy"; return; }
  tq=$(real_launch droid "只回复：好") || { bad "no droid (quit)"; return; }
  hcx wait "$td" --timeout 120 >/dev/null 2>&1; hcx wait "$ta" --timeout 120 >/dev/null 2>&1; hcx wait "$tq" --timeout 120 >/dev/null 2>&1
  delegate "$td" droid "只回复：好" 0; tc=$(children_of "$td" | head -1); [ -n "$tc" ] && created "$tc"
  [ -n "$tc" ] && hcx wait "$tc" --timeout 90 >/dev/null 2>&1
  hcx keys "$tq" ctrl+c >/dev/null; sleep 0.25; hcx keys "$tq" ctrl+c >/dev/null; wait_until 15 is_at_shell "$tq" || warn "quit droid not at shell"
  sleep 3 # allow watch-exit's 2 s confirmation window to mark the quit segment ended before simulating a crash
  for t in $td $ta $tq $tc; do note "$t before: $(segs "$t" | tr -d '\n' | cut -c1-400)"; done
  hp=$(steer_dev_holder_pid) || { bad "refusing: holder pid not verified as steer-dev"; return; }
  note "killing steer-dev holder $hp: $(ps -o command= -p "$hp")"
  kill "$hp"
  wait_until 90 sh -c "HC_SESSION=steer-dev hc server status --json 2>/dev/null | grep -q '\"live\":[1-9]'" || { bad "core did not come back in 90 s"; return; }
  sleep 45
  for t in $td $ta; do
    [ -z "$t" ] && continue
    if not_at_shell "$t"; then ok "$t resumed: $(fg "$t" argv | cut -c1-160)"; else bad "$t not resumed"; fi
    [ "$(hcx read "$t" --lines 40 2>/dev/null | grep -c 'run [a-z]* --resume')" -le 1 ] || bad "$t duplicate resume lines"
  done
  if [ -n "$tc" ]; then
    local tc_live
    tc_live=$(children_of "$td" | head -1)
    [ -n "$tc_live" ] && [ "$tc_live" != "$tc" ] && created "$tc_live"
    if [ -n "$tc_live" ] && not_at_shell "$tc_live"; then
      ok "child resumed ($tc -> $tc_live): $(fg "$tc_live" argv | cut -c1-160)"
    else
      bad "child $tc not resumed (children of $td: $(children_of "$td"))"
    fi
  fi
  is_at_shell "$tq" && ok "$tq (quit by user) not resumed" || bad "$tq was resumed"
  fg "$ta" argv | grep -q -- '--conversation' && ok "agy resumed with --conversation" || warn "agy argv: $(fg "$ta" argv | cut -c1-200)"
  t_N01
}

# ---- C: settings ----
open_settings() { sdo "steer-sidebar.settings:$1"; sleep 2; }
settings_set() { sdo "steer-settings.set:$1:$2=$3"; sleep 1.5; }
t_C01() {   # general: theme + sounds
  open_settings general; "$STEER" shot "$RUN/C01-general.png" >/dev/null 2>&1
  settings_set prefs appearance '"light"'
  [ "$(json_get prefs appearance)" = '"light"' ] && ok "appearance=light written" || bad "appearance: $(json_get prefs appearance)"
  "$STEER" shot "$RUN/C01-light.png" >/dev/null 2>&1
  settings_set prefs appearance '"dark"'; "$STEER" shot "$RUN/C01-dark.png" >/dev/null 2>&1
  settings_set prefs sounds.enabled false
  [ "$(json_get prefs sounds.enabled)" = false ] && ok "sounds.enabled=false written" || bad "sounds: $(json_get prefs sounds.enabled)"
  ok "screenshots C01-light/dark.png to compare"
  close_overlays
}
t_C02() {   # agent: default agent preselected on the launch card
  use_fakes
  open_settings agent; "$STEER" shot "$RUN/C02-agent.png" >/dev/null 2>&1
  settings_set steer agents.default '"droid"'
  [ "$(json_get steer agents.default)" = '"droid"' ] && ok "agents.default=droid written" || bad "agents.default: $(json_get steer agents.default)"
  close_overlays
  local before="$RUN/before.c02" t
  live_terms >"$before"
  sdo steer-sidebar.launch; sleep 2; sdo "steer-launch.folder:$REPO"; sdo steer-launch.go
  t=$(new_term "$before" 20) && created "$t"
  [ -n "$t" ] && wait_until 15 has_fake "$t" droid && ok "launch card defaulted to droid ($t)" || bad "launch card did not default to droid"
}
t_C03() {   # collab: max / allowed reach steer rules
  open_settings collab
  settings_set steer collab.max 2
  settings_set steer collab.allowed '["droid","agy"]'
  "$STEER" rules | grep -q '只能是 droid 或 agy，同时最多 2 个' && ok "steer rules follows collab.max/allowed" || bad "rules: $("$STEER" rules | sed -n 2p)"
  "$STEER" shot "$RUN/C03-collab.png" >/dev/null 2>&1
  settings_set steer collab.report false
  "$STEER" rules | grep -q '要求子 Agent' && bad "report=false still asks children to hc send" || ok "report=false drops the report rule"
  close_overlays
}
t_C04() {   # handoff page
  open_settings handoff
  settings_set steer handoff.default_to '"droid"'
  settings_set steer handoff.restate false
  [ "$(json_get steer handoff.default_to)" = '"droid"' ] && [ "$(json_get steer handoff.restate)" = false ] && ok "handoff.default_to / restate written" || bad "handoff keys: $(json_get steer handoff)"
  "$STEER" shot "$RUN/C04-handoff.png" >/dev/null 2>&1
  close_overlays
}
t_C05() {   # projects page: editor
  open_settings projects
  settings_set steer projects.editor '"Zed"'
  [ "$(json_get steer projects.editor)" = '"Zed"' ] && ok "projects.editor written" || bad "editor: $(json_get steer projects.editor)"
  "$STEER" shot "$RUN/C05-projects.png" >/dev/null 2>&1
  close_overlays
}
t_C06() {   # terminal page: font size takes effect live
  local before; before=$("$STEER" status | py 'import json,sys; print(json.load(sys.stdin).get("font_size"))')
  open_settings terminal
  settings_set prefs font_size 15; sleep 1
  local now; now=$("$STEER" status | py 'import json,sys; print(json.load(sys.stdin).get("font_size"))')
  [ "$now" = "15.0" ] || [ "$now" = 15 ] && ok "font_size $before -> $now live" || bad "font_size $before -> $now"
  settings_set prefs terminal_line_height 1.2
  [ "$(json_get prefs terminal_line_height)" = 1.2 ] && ok "line height written" || bad "line height: $(json_get prefs terminal_line_height)"
  "$STEER" shot "$RUN/C06-terminal.png" >/dev/null 2>&1
  close_overlays
}
t_C07() {   # archive page: auto-resume toggle
  open_settings archive
  settings_set steer archive.auto_resume false
  [ "$(json_get steer archive.auto_resume)" = false ] && ok "archive.auto_resume=false written" || bad "auto_resume: $(json_get steer archive.auto_resume)"
  "$STEER" shot "$RUN/C07-archive.png" >/dev/null 2>&1
  close_overlays
}
t_C08() {   # unknown keys survive a settings write
  json_set steer e2e_unknown '{"keep":[1,2,{"x":"中文"}]}'
  json_set prefs e2e_unknown '"keep me"'
  open_settings collab
  settings_set steer collab.max 4
  settings_set prefs font_ligatures true
  [ "$(json_get steer e2e_unknown)" = '{"keep": [1, 2, {"x": "中文"}]}' ] && ok "unknown key kept in steer.json" || bad "steer.json unknown key: $(json_get steer e2e_unknown)"
  [ "$(json_get prefs e2e_unknown)" = '"keep me"' ] && ok "unknown key kept in settings.json" || bad "settings.json unknown key: $(json_get prefs e2e_unknown)"
  [ "$(json_get steer collab.max)" = 4 ] && ok "the change itself landed" || bad "collab.max: $(json_get steer collab.max)"
  close_overlays
}
t_C09() {   # corrupt steer.json
  printf '{ "collab": { "max": 2, }' >"$STEER_HOME/steer.json"
  "$STEER" rules | grep -q '同时最多 3 个' && ok "steer rules falls back to defaults" || bad "rules with corrupt file: $("$STEER" rules | sed -n 2p)"
  open_settings collab; "$STEER" shot "$RUN/C09-corrupt.png" >/dev/null 2>&1
  settings_set steer collab.max 5
  grep -q '"max": 2, }' "$STEER_HOME/steer.json" && ok "corrupt file not overwritten by settings (expect 「不是有效的 JSON，改动不会保存」 in C09-corrupt.png)" || bad "settings overwrote the corrupt file"
  close_overlays
}

# ---- G / F: panels (screenshots; content checks are manual) ----
panel() { sdo layout.select --stack panel-body --child "$1"; sdo layout.show --id panel; sleep 1.5; }
t_G01() { panel changes; "$STEER" shot "$RUN/G01-changes.png" >/dev/null 2>&1 && ok "changes panel screenshot $RUN/G01-changes.png" || bad "shot failed"; }
t_F01() { panel files; "$STEER" shot "$RUN/F01-files.png" >/dev/null 2>&1 && ok "files panel screenshot $RUN/F01-files.png" || bad "shot failed"; }
t_I01() { panel info; "$STEER" shot "$RUN/I01-info.png" >/dev/null 2>&1 && ok "info panel screenshot $RUN/I01-info.png" || bad "shot failed"; }
t_G06() {   # fixtures for the manual changes/files checks: huge diff, binary, 10k files
  local big=/private/var/tmp/steer-dev/e2e-big-repo
  if [ ! -d "$big/.git" ]; then
    mkdir -p "$big" && git -C "$big" init -q
    py 'import os,sys
r=sys.argv[1]
for i in range(10000):
    d=os.path.join(r,"src","d%03d"%(i//100)); os.makedirs(d,exist_ok=True)
    open(os.path.join(d,"f%05d.txt"%i),"w").write("line %d\n"%i)
open(os.path.join(r,"huge.txt"),"w").write(("x"*200+"\n")*50000)
open(os.path.join(r,"blob.bin"),"wb").write(os.urandom(2_000_000))
open(os.path.join(r,"longline.txt"),"w").write("y"*300000)' "$big"
    git -C "$big" add -A >/dev/null && git -C "$big" -c user.name=e2e -c user.email=e2e@localhost commit -qm base
    py 'import os,sys
r=sys.argv[1]
for i in range(0,10000,4):
    p=os.path.join(r,"src","d%03d"%(i//100),"f%05d.txt"%i); open(p,"a").write("changed\n")' "$big"
  fi
  ok "fixture $big: 10k files, 2,500 modified, huge.txt 10 MB, blob.bin, longline.txt (use for G05/F05/X05)"
}

# ---- T / P / X ----
t_T01() {
  json_set prefs appearance '"light"'; sleep 2; "$STEER" shot "$RUN/T01-light.png" >/dev/null 2>&1
  json_set prefs appearance '"dark"'; sleep 2; "$STEER" shot "$RUN/T01-dark.png" >/dev/null 2>&1
  ok "screenshots T01-light.png / T01-dark.png (compare with DESIGN tokens)"
}
steer_pid() { pgrep -f 'SteerDev.app/Contents/MacOS/SteerDev$' | head -1; }
t_P01() {   # idle CPU / RSS
  local pid; pid=$(steer_pid); [ -n "$pid" ] || { bad "SteerDev not running"; return; }
  local res; res=$(py 'import subprocess,sys,time
pid=sys.argv[1]; c=[]; r=[]
for _ in range(15):
    o=subprocess.run(["ps","-o","%cpu=,rss=","-p",pid],capture_output=True,text=True).stdout.split()
    if len(o)==2: c.append(float(o[0])); r.append(int(o[1]))
    time.sleep(1)
print("%.1f %.1f %d"%(sum(c)/max(len(c),1), max(c or [0]), max(r or [0])//1024))' "$pid")
  local avg max rss; avg=$(echo "$res" | cut -d' ' -f1); max=$(echo "$res" | cut -d' ' -f2); rss=$(echo "$res" | cut -d' ' -f3)
  note "pid $pid cpu avg $avg max $max rss ${rss}MB"
  if py "import sys; sys.exit(0 if $avg<=3 else 1)"; then ok "idle CPU avg ${avg}% (max ${max}%)"
  elif py "import sys; sys.exit(0 if $avg<=10 else 1)"; then warn "idle CPU avg ${avg}% (>3%)"
  else bad "idle CPU avg ${avg}% (>10%)"; fi
  [ "$rss" -le 800 ] && ok "RSS ${rss} MB" || warn "RSS ${rss} MB (>800)"
}
t_P02() {   # process spawn rate under SteerDev and the steer-dev core
  local pid hp; pid=$(steer_pid); hp=$(steer_dev_holder_pid)
  local res; res=$(py 'import subprocess,sys,time,collections
roots=[p for p in sys.argv[1:] if p]
def snap():
    out=subprocess.run(["ps","-A","-o","pid=,ppid=,comm="],capture_output=True,text=True).stdout
    rows={}
    for l in out.splitlines():
        p=l.split(None,2)
        if len(p)==3: rows[p[0]]=(p[1],p[2])
    return rows
def under(rows,root):
    out=set(); stack=[root]
    kids=collections.defaultdict(list)
    for p,(pp,_) in rows.items(): kids[pp].append(p)
    while stack:
        x=stack.pop()
        for k in kids.get(x,[]):
            if k not in out: out.add(k); stack.append(k)
    return out
first=snap(); base={r:under(first,r) for r in roots}; seen={r:set() for r in roots}; names=collections.Counter()
t0=time.time()
while time.time()-t0<30:
    rows=snap()
    for r in roots:
        for p in under(rows,r)-base[r]:
            if p not in seen[r]: seen[r].add(p); names[rows[p][1].split("/")[-1]]+=1
    time.sleep(0.2)
print(" ".join(str(len(seen[r])*2) for r in roots)); print(", ".join("%s×%d"%kv for kv in names.most_common(8)))' "$pid" "$hp")
  local rates; rates=$(echo "$res" | head -1); note "top: $(echo "$res" | tail -1)"
  local app; app=$(echo "$rates" | cut -d' ' -f1)
  [ "$app" -le 30 ] && ok "SteerDev spawns ${app}/min idle (core: $(echo "$rates" | cut -d' ' -f2)/min); top: $(echo "$res" | tail -1)" \
    || { [ "$app" -le 120 ] && warn "SteerDev spawns ${app}/min idle; top: $(echo "$res" | tail -1)" || bad "SteerDev spawns ${app}/min idle; top: $(echo "$res" | tail -1)"; }
}
t_X02() {   # hc / herdr-core missing from PATH
  local out
  out=$(env -u HC_TERMINAL_ID PATH=/usr/bin:/bin "$STEER" rules 2>&1) && echo "$out" | grep -q 'hc --skill' && ok "steer rules works without hc on PATH" || bad "steer rules: $out"
  out=$(echo '{"model":"m"}' | env -u HC_TERMINAL_ID PATH=/usr/bin:/bin "$STEER" statusline droid 2>&1) && [ -n "$out" ] && ok "statusline works without hc on PATH" || bad "statusline: $out"
  out=$(env PATH=/usr/bin:/bin "$STEER" history t-e2e-none --out "$RUN/X02.md" 2>&1) && ok "history without hc: $out" || bad "history: $out"
}
t_X04() {   # folder deleted under a session
  use_fakes
  local d=/private/var/tmp/steer-dev/e2e-gone t
  mkdir -p "$d"; git -C "$d" init -q 2>/dev/null
  t=$(card_launch claude "$d" "" 0) || { bad "no session"; return; }
  focus_term "$t"; rm -rf "$d"; sleep 2
  panel changes; "$STEER" shot "$RUN/X04-changes.png" >/dev/null 2>&1
  panel files; "$STEER" shot "$RUN/X04-files.png" >/dev/null 2>&1
  "$STEER" status >/dev/null 2>&1 && ok "app alive after its folder was deleted; see X04-*.png (expect empty/error states, no crash)" || bad "app stopped answering"
  "$STEER" status | grep -q '"errors": \[\]' && ok "no mod errors" || warn "mod errors: $("$STEER" status | py 'import json,sys; print(json.load(sys.stdin).get("errors"))')"
}
t_X05() {   # 10k-file repo: responsiveness
  use_fakes
  t_G06 >/dev/null
  local big=/private/var/tmp/steer-dev/e2e-big-repo t t0 t1
  t=$(card_launch claude "$big" "" 0) || { bad "no session"; return; }
  focus_term "$t"; panel changes; panel files
  t0=$(py 'import time; print(time.time())'); "$STEER" status >/dev/null; t1=$(py 'import time; print(time.time())')
  local ms; ms=$(py "print(int(($t1-$t0)*1000))")
  [ "$ms" -lt 1000 ] && ok "steer status answers in ${ms} ms with the 10k repo open" || bad "steer status took ${ms} ms"
  "$STEER" shot "$RUN/X05-big.png" >/dev/null 2>&1
  t_P01
}

# ---- N: PinGate ----
t_N01() {
  local pids p env cmd n=0
  pids=$(pgrep -f '/opt/homebrew/bin/agy|antigravity' 2>/dev/null)
  for p in $pids; do
    cmd=$(ps -o command= -p "$p" 2>/dev/null); case "$cmd" in *agy*|*antigravity-cli*) ;; *) continue ;; esac
    case "$cmd" in *antigravity-ide*|*Antigravity.app*) continue ;; esac
    n=$((n+1))
    env=$(ps eww -o command= -p "$p" 2>/dev/null)
    echo "$env" | grep -q 'HTTPS_PROXY=http://127.0.0.1:17899' && ok "pid $p proxied" || bad "pid $p has no PinGate proxy env: $(echo "$cmd" | cut -c1-120)"
    lsof -nP -a -p "$p" -iTCP -sTCP:ESTABLISHED 2>/dev/null | awk 'NR>1{print $9}' | grep -v -- '->127\.0\.0\.1:' | grep -v -- '->\[::1\]:' | grep -q . \
      && bad "pid $p has non-loopback connections" || note "pid $p sockets loopback only"
  done
  [ $n -eq 0 ] && ok "no agy process running (nothing to check)"
}
t_N02() {
  local out code
  out=$(pingate audit 2>&1); code=$?
  note "$out"
  case $code in 0) ok "pingate audit: protected" ;; 3) warn "pingate stopped (exit 3)" ;; *) bad "pingate audit exit $code: $(echo "$out" | tail -3 | tr '\n' ' ')" ;; esac
}

# ---- V: privacy ----
t_V01() {
  local strict content f
  strict=$(cd "$STEER_HOME" && grep -rIlE "$EMAIL_RE" run shared.json view.json seen.json telemetry sessions/*/segments.json 2>/dev/null)
  for f in $strict; do
    if grep -IohE "$EMAIL_RE" "$STEER_HOME/$f" | grep -vqE 'noreply|@localhost|@example\.(com|org)'; then bad "email in $f"; fi
  done
  content=$(cd "$STEER_HOME" && grep -rIlE "$EMAIL_RE" sessions --include='*.md' 2>/dev/null)
  for f in $content; do
    if grep -IohE "$EMAIL_RE" "$STEER_HOME/$f" | grep -vqE 'noreply|@localhost|@example\.(com|org)'; then
      warn "conversation export $f contains an email ($(grep -IohE "$EMAIL_RE" "$STEER_HOME/$f" | grep -vE 'noreply' | sed -E 's/^[^@]{0,2}[^@]*@/***@/' | sort -u | tr '\n' ' '))"
    fi
  done
  [ "$T_STATUS" = PASS ] && ok "no email in status, shared state, telemetry, segments or exports"
}

# =====================================================================
# Registry (IDs match docs/STEER-E2E.md)
# =====================================================================
reg E01 ro "隔离环境与 dev app 在线" t_E01
reg E03 ro "全局配置基线（只记 sha/mtime/标记数）" t_E03
reg E04 ro "全局配置与基线对比" t_E04
reg L01 rw "启动卡片·各 CLI 无任务·按会话注入（假 CLI）" t_L01
reg L02 rw "启动卡片·带任务原样传入（假 CLI）" t_L02
reg L03 rw "任务含引号/中文/emoji/\$(…)（假 CLI）" t_L03
reg L04 rw "任务含换行：--task / --task-file（假 CLI）" t_L04
reg L05 rw "任务以 - 开头不被当成参数（假 CLI）" t_L05
reg L06 rw "新建 worktree 启动（假 CLI）" t_L06
reg L07 rw "非 git 目录勾 worktree 报错" t_L07
reg L08 agent "真实 CLI 无任务启动" t_L08
reg L09 agent "真实 CLI 带任务启动并回复" t_L09
reg L10 agent "真实 CLI 接受以 - 开头的任务" t_L10
reg L11 rw "--child 不注入协作规则" t_L11
reg L12 rw "设置里的模型/努力程度/额外参数进入命令行" t_L12
reg L13 ro "缺少 PinGate 脚本时拒绝启动 agy" t_L13
reg L14 ro "未知 Agent 拒绝" t_L14
reg L15 manual "启动卡片：未安装的 CLI 置灰、选择文件夹…、Enter 提交" -
reg S01 ro "状态栏格式（claude/agy/droid，缺字段省略）" t_S01
reg S02 ro "状态栏永不显示邮箱" t_S02
reg S03 ro "run/status 文件无邮箱、只含允许字段" t_S03
reg S04 agent "终端里实际显示的状态栏" t_S04
reg S05 manual "状态四态切换与窄宽度省略顺序" -
reg S06 rw "statusline 落盘内容（去邮箱）" t_S06
reg B01 ro "steer ls 覆盖所有活终端" t_B01
reg B02 manual "收件箱：只收待确认/已完成，卡片写出在问什么" -
reg B03 ro "子 Agent 挂在父会话下（数据层）" t_B03
reg B04 manual "搜索：标题/Agent/终端编号/目录/子行命中、高亮、结果数" -
reg B05 manual "搜索范围：收件箱与工作区同时、不搜内容时的表现" -
reg B06 manual "角标：收件箱计数、Dock 角标=待确认数" -
reg B07 manual "空状态：还没有会话/没有待确认/没有匹配" -
reg B08 rw "侧栏截图存证" t_B08
reg D01 rw "委派只读子任务（假 CLI）" t_D01
reg D02 rw "委派可写子任务到新 worktree（假 CLI）" t_D02
reg D03 manual "可写+当前 worktree 的冲突警告" -
reg D04 rw "同时运行上限" t_D04
reg D05 rw "不在允许列表的 Agent 不能选" t_D05
reg D06 agent "真实子 Agent 用 hc send 汇报" t_D06
reg D07 manual "主 Agent 按规则自行并行委派" -
reg H01 rw "命令行交接：同终端、分段、复述并等待（假 CLI）" t_H01
reg H02 rw "补充说明含特殊字符原样传递（假 CLI）" t_H02
reg H03 rw "交接卡片 steer do 流程（假 CLI）" t_H03
reg H04 rw "接手方不可用时不结束原 Agent" t_H04
reg H05 rw "交接后子 Agent 仍在" t_H05
reg H06 rw "交接设置改变提示词" t_H06
reg H07 agent "真实 droid→agy：完整复述并等待确认" t_H07
reg H08 manual "各方向交接矩阵（agy/droid/devin/claude/codex）" -
reg H09 manual "终端顶部交接记录行与协作记录" -
reg A01 ro "segments.json 结构正确" t_A01
reg A02 ro "导出 history 段数与 segments 一致" t_A02
reg A03 rw "一个终端先后多个 Agent 的分段（假 CLI）" t_A03
reg A04 manual "导出内容含各 CLI 真实对话" -
reg A05 rw "segments.json 损坏时导出不崩" t_A05
reg R01 ro "已存档终端都有 revive.auto=off" t_R01
reg R02 ro "没有重复的恢复命令行" t_R02
reg R03 rw "用户退出的 Agent 不恢复" t_R03
reg R04 rw "丢失的 Agent 按原会话恢复且不发消息" t_R04
reg R05 rw "关闭自动恢复后不恢复" t_R05
reg R06 rw "120 秒内不重复恢复" t_R06
reg R07 crash "core 崩溃：活 Agent/子 Agent 恢复，退出的不恢复" t_R07
reg R08 manual "嵌套 shell 中退出的 Agent" -
reg C01 rw "设置·通用：主题、提示音" t_C01
reg C02 rw "设置·Agent：默认 Agent 生效" t_C02
reg C03 rw "设置·协作规则：上限/允许/汇报进 steer rules" t_C03
reg C04 rw "设置·交接：默认接手、复述" t_C04
reg C05 rw "设置·项目与 worktree：编辑器" t_C05
reg C06 rw "设置·终端：字号实时生效、行高" t_C06
reg C07 rw "设置·会话存档：自动恢复开关" t_C07
reg C08 rw "未知键保留" t_C08
reg C09 rw "steer.json 损坏：默认值、不覆盖" t_C09
reg C10 manual "设置搜索、Esc 关闭、版本号" -
reg G01 rw "变更面板截图" t_G01
reg G02 manual "变更：diff、增删数、提交记录" -
reg G03 manual "变更：范围切换（主分支/子 worktree）" -
reg G04 manual "变更：退回修改发给会话、暂存并提交" -
reg G05 manual "变更：非 git 目录、超大 diff、二进制" -
reg G06 rw "准备大仓库/大文件夹具" t_G06
reg F01 rw "文件面板截图" t_F01
reg F02 manual "文件：搜索名称与内容、树、预览、在编辑器中打开" -
reg F05 manual "文件：二进制/超大文件、已删除文件夹、5000 项上限" -
reg I01 rw "会话信息面板截图" t_I01
reg I02 manual "会话信息：模型/上下文/额度、子 Agent 汇总、协作记录、历史、子会话视图" -
reg K01 manual "面包屑：分支 · 任务 · t4，子会话 t4 › …" -
reg T01 rw "浅色/深色截图" t_T01
reg W01 manual "窗口窄/宽缩放" -
reg P01 ro "空闲 CPU/RSS" t_P01
reg P02 ro "空闲时进程创建速率" t_P02
reg P03 manual "3 个工作中的 Agent 时 CPU/RSS/进程速率" -
reg X01 manual "core 停止（hc server stop）时界面" -
reg X02 ro "PATH 中没有 hc" t_X02
reg X04 rw "会话目录被删除" t_X04
reg X05 rw "1 万文件的仓库" t_X05
reg N01 ro "每个 agy 进程都走 PinGate 代理" t_N01
reg N02 ro "pingate audit" t_N02
reg V01 ro "STEER_HOME 内无邮箱" t_V01

# =====================================================================
# Runner
# =====================================================================
selected() { # id
  [ -z "$ONLY" ] && return 0
  local IFS=,; local x
  for x in $ONLY; do case "$1" in "$x"|"$x"[0-9]*) return 0 ;; esac; done
  return 1
}
allowed_tier() {
  case "$1" in ro) return 0 ;; rw) [ $ALLOW_RW = 1 ] ;; agent) [ $ALLOW_AGENT = 1 ] ;; crash) [ $ALLOW_CRASH = 1 ] ;; *) return 1 ;; esac
}

if [ $LIST = 1 ]; then
  i=0
  while [ $i -lt ${#IDS[@]} ]; do printf '%-4s %-6s %s\n' "${IDS[$i]}" "${TIERS[$i]}" "${TITLES[$i]}"; i=$((i+1)); done
  exit 0
fi

guard_env
RUN=${OUT:-$OUT_ROOT/$(date +%Y%m%d-%H%M%S)}
mkdir -p "$RUN"; CREATED="$RUN/created-terminals"; CREATED_WT="$RUN/created-worktrees"; : >"$CREATED"; : >"$CREATED_WT"
backup_settings
trap 'cleanup' EXIT
trap 'exit 130' INT TERM
echo "steer-e2e  run dir $RUN  tiers: ro$([ $ALLOW_RW = 1 ] && echo ,rw)$([ $ALLOW_AGENT = 1 ] && echo ,agent)$([ $ALLOW_CRASH = 1 ] && echo ,crash)"

NP=0; NF=0; NW=0; NS=0
i=0
while [ $i -lt ${#IDS[@]} ]; do
  id=${IDS[$i]}; tier=${TIERS[$i]}; title=${TITLES[$i]}; fn=${FNS[$i]}
  i=$((i+1))
  selected "$id" || continue
  LOG="$RUN/$id.log"; : >"$LOG"; T_STATUS=PASS; T_EVID=""
  if [ "$tier" = manual ]; then skipme manual "docs/STEER-E2E.md $id"
  elif ! allowed_tier "$tier"; then skipme "$tier" "needs --$([ "$tier" = agent ] && echo agents || echo "$tier")"
  else "$fn"; fi
  case "$T_STATUS" in PASS) NP=$((NP+1)) ;; FAIL) NF=$((NF+1)) ;; WARN) NW=$((NW+1)) ;; *) NS=$((NS+1)) ;; esac
  printf '%-14s %-4s %s — %s\n' "$T_STATUS" "$id" "$title" "$T_EVID" | tee -a "$RUN/summary.txt"
done
echo "PASS $NP  WARN $NW  FAIL $NF  SKIP $NS   logs: $RUN" | tee -a "$RUN/summary.txt"
[ $NF -eq 0 ]
