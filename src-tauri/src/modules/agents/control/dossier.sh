#!/bin/sh
# dossier-cli: managed by Dossier
# Start and message Dossier agent threads from a terminal or a script. It
# talks to Dossier's local API on 127.0.0.1 with the port and token Dossier
# writes to cli.json (Settings > Agents > Local API). Reinstall it from there
# to update it.
set -u

CFG=${DOSSIER_CLI_CONFIG:-"$HOME/Library/Application Support/@APP_ID@/cli.json"}

usage() {
	cat <<'EOF'
usage:
  dossier threads [repo]            list threads: id, state, repo, title
  dossier repos                     list repositories
  dossier start <repo> <prompt> [--wait] [--timeout <s>] [--model auto|opus|fable]
                [--mode auto|manual|acceptEdits|plan] [--effort low|medium|high|max] [--base <branch>]
  dossier send <thread> <message> [--wait] [--timeout <s>]
  dossier status <thread>
  dossier wait <thread> [--timeout <s>]

A prompt or message of "-" is read from standard input. A thread can be
named by its first few characters. start prints the new thread's id.
With --wait (or wait): exit 0 when the run is done, 1 when it failed or
was cancelled, 2 when it waits for you in Dossier, 3 when it is still
running after the timeout (default and maximum 600 seconds).
EOF
}

die() {
	printf 'dossier: %s\n' "$*" >&2
	exit 64
}

[ $# -gt 0 ] || { usage >&2; exit 64; }
case $1 in -h|--help|help) usage; exit 0 ;; esac

command -v curl >/dev/null 2>&1 || die "curl is required"
[ -r "$CFG" ] || die "no $CFG; turn on the local API in Dossier > Settings > Agents"
PORT=$(sed -n 's/^ *"port": *\([0-9][0-9]*\).*/\1/p' "$CFG")
TOKEN=$(sed -n 's/^ *"token": *"\([0-9a-f][0-9a-f]*\)".*/\1/p' "$CFG")
[ -n "$PORT" ] && [ -n "$TOKEN" ] || die "could not read the port and token from $CFG"
BASE="http://127.0.0.1:$PORT"

TMP=$(umask 077 && mktemp -d "${TMPDIR:-/tmp}/dossier.XXXXXX") || die "could not make a temporary folder"
trap 'rm -rf "$TMP"' EXIT
trap 'exit 130' INT TERM
# The token goes to curl in a private file, never on its command line.
(umask 077 && printf 'Authorization: Bearer %s\n' "$TOKEN" >"$TMP/auth")

# Standard input as one JSON string: jq when installed, else awk.
json_str() {
	if command -v jq >/dev/null 2>&1; then
		jq -Rs .
		return
	fi
	LC_ALL=C awk '
		BEGIN { for (i = 1; i < 32; i++) ctl[sprintf("%c", i)] = i; printf "\"" }
		{
			if (NR > 1) printf "\\n"
			n = length($0); out = ""
			for (i = 1; i <= n; i++) {
				c = substr($0, i, 1)
				if (c == "\\") out = out "\\\\"
				else if (c == "\"") out = out "\\\""
				else if (c in ctl) out = out sprintf("\\u%04x", ctl[c])
				else out = out c
			}
			printf "%s", out
		}
		END { printf "\"" }'
}

# The text of an argument, or standard input for "-".
text_of() {
	if [ "$1" = "-" ]; then cat; else printf '%s' "$1"; fi
}

check_thread() {
	case $1 in
		'' | *[!0-9a-fA-F-]*) die "not a thread id: $1" ;;
	esac
}

# api METHOD PATH [BODY_FILE] [MAX_SECONDS]: the response body on stdout;
# on an HTTP error the message goes to stderr and the script exits 1.
api() {
	_method=$1 _path=$2 _data=${3:-} _max=${4:-120}
	set -- -sS -X "$_method" -H "@$TMP/auth" -H 'Accept: text/plain' --max-time "$_max" -o "$TMP/out" -w '%{http_code}'
	if [ -n "$_data" ]; then
		set -- "$@" -H 'Content-Type: application/json' --data-binary "@$_data"
	fi
	_code=$(curl "$@" "$BASE$_path") || die "could not reach Dossier at $BASE; is it running with the local API on?"
	case $_code in
		2??) cat "$TMP/out" ;;
		*)
			printf 'dossier: ' >&2
			cat "$TMP/out" >&2
			exit 1
			;;
	esac
}

# wait_for THREAD SECONDS: print the status and exit with the --wait code.
wait_for() {
	api GET "/v1/threads/$1/wait?timeout=$2" '' $(($2 + 30)) >"$TMP/wait"
	cat "$TMP/wait"
	_head=$(sed -n '1,/^$/p' "$TMP/wait")
	_state=$(printf '%s\n' "$_head" | sed -n 's/^state: //p' | head -n 1)
	if printf '%s\n' "$_head" | grep -q '^timed out: yes$'; then exit 3; fi
	case $_state in
		done | idle) exit 0 ;;
		needs_you | paused_limit) exit 2 ;;
		*) exit 1 ;;
	esac
}

timeout_arg() {
	case $1 in
		'' | *[!0-9]*) die "--timeout takes a number of seconds" ;;
	esac
	[ "$1" -ge 1 ] && [ "$1" -le 600 ] || die "--timeout is 1 to 600 seconds"
}

cmd=$1
shift
WAIT=0 TIMEOUT=600 MODEL='' MODE='' EFFORT='' BRANCH=''
# Flags may come anywhere; the rest are the positional arguments.
NPOS=0
P1='' P2=''
while [ $# -gt 0 ]; do
	case $1 in
		--wait) WAIT=1 ;;
		--timeout) [ $# -ge 2 ] || die "--timeout needs a value"; timeout_arg "$2"; TIMEOUT=$2; shift ;;
		--model) [ $# -ge 2 ] || die "--model needs a value"; MODEL=$2; shift ;;
		--mode) [ $# -ge 2 ] || die "--mode needs a value"; MODE=$2; shift ;;
		--effort) [ $# -ge 2 ] || die "--effort needs a value"; EFFORT=$2; shift ;;
		--base) [ $# -ge 2 ] || die "--base needs a value"; BRANCH=$2; shift ;;
		--) shift; break ;;
		--*) die "unknown option $1" ;;
		*)
			NPOS=$((NPOS + 1))
			case $NPOS in
				1) P1=$1 ;;
				2) P2=$1 ;;
				*) die "too many arguments (quote the prompt)" ;;
			esac
			;;
	esac
	shift
done
while [ $# -gt 0 ]; do
	NPOS=$((NPOS + 1))
	case $NPOS in
		1) P1=$1 ;;
		2) P2=$1 ;;
		*) die "too many arguments (quote the prompt)" ;;
	esac
	shift
done

# field NAME VALUE: `,"NAME":"VALUE"` when VALUE is set.
field() {
	[ -n "$2" ] || return 0
	printf ',"%s":' "$1"
	printf '%s' "$2" | json_str
}

case $cmd in
	threads)
		[ "$NPOS" -le 1 ] || die "usage: dossier threads [repo]"
		if [ -n "$P1" ]; then
			case $P1 in *[!A-Za-z0-9._-]*) die "not a repository name: $P1" ;; esac
			api GET "/v1/threads?repo=$P1"
		else
			api GET /v1/threads
		fi
		;;
	repos)
		api GET /v1/repos
		;;
	start)
		[ "$NPOS" -eq 2 ] || die "usage: dossier start <repo> <prompt> [--wait]"
		{
			printf '{"repo":'
			printf '%s' "$P1" | json_str
			printf ',"prompt":'
			text_of "$P2" | json_str
			field model "$MODEL"
			field mode "$MODE"
			field effort "$EFFORT"
			field base "$BRANCH"
			printf '}'
		} >"$TMP/body" || die "could not build the request"
		api POST /v1/threads "$TMP/body" >"$TMP/id"
		id=$(head -n 1 "$TMP/id")
		printf '%s\n' "$id"
		if [ "$WAIT" -eq 1 ]; then
			check_thread "$id"
			wait_for "$id" "$TIMEOUT"
		fi
		;;
	send)
		[ "$NPOS" -eq 2 ] || die "usage: dossier send <thread> <message> [--wait]"
		check_thread "$P1"
		{
			printf '{"message":'
			text_of "$P2" | json_str
			printf '}'
		} >"$TMP/body" || die "could not build the request"
		api POST "/v1/threads/$P1/messages" "$TMP/body" >"$TMP/id"
		id=$(head -n 1 "$TMP/id")
		if [ "$WAIT" -eq 1 ]; then
			check_thread "$id"
			wait_for "$id" "$TIMEOUT"
		fi
		printf '%s\n' "$id"
		;;
	status)
		[ "$NPOS" -eq 1 ] || die "usage: dossier status <thread>"
		check_thread "$P1"
		api GET "/v1/threads/$P1"
		;;
	wait)
		[ "$NPOS" -eq 1 ] || die "usage: dossier wait <thread> [--timeout <s>]"
		check_thread "$P1"
		wait_for "$P1" "$TIMEOUT"
		;;
	*)
		usage >&2
		exit 64
		;;
esac
