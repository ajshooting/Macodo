#!/bin/zsh
# build/Macodo.app を /Applications に入れる（既存のものはゴミ箱へ）。
# 自動起動が登録済みなら、入れ替えの前に解除し、入れ替えたあとに登録し直して、デーモンが
# 本当に起動したか（DB に起動時刻が書かれたか）まで確かめる。
#
#   scripts/build-app.sh && scripts/install-app.sh
#
# 背景（docs/PLATFORM-NOTES.md）: SMAppService のデーモンには、登録時の実行ファイルにもとづく起動条件
# （LWCR）が付く。launchd が起動するのは launcher（ほぼ変更しない）なので通常はずれないが、ずれて起動を
# 拒否された場合は、約 30 秒後にシステムが古い条件を無効にするので、それを待って登録し直す。
set -euo pipefail

ROOT=${0:A:h:h}
SRC=$ROOT/build/Macodo.app
DEST=/Applications/Macodo.app
JOB="gui/$(id -u)/app.macodo.agent"
DB="$HOME/Library/Application Support/Macodo/macodo.sqlite3"

[[ -d "$SRC" ]] || { echo "先に scripts/build-app.sh を実行してください" >&2; exit 1; }

wait_gone() { for _ in {1..30}; do launchctl print "$JOB" >/dev/null 2>&1 || return 0; sleep 1; done; return 1; }
# デーモンが起動して、起動時刻（daemon.started）を $1 以降に書いたか
wait_started() {
  local since=$1
  for _ in {1..40}; do
    local s=""
    s=$(sqlite3 -readonly "$DB" "select value from kv where key='daemon.started'" 2>/dev/null || true)
    [[ -n "$s" && "$s" -ge "$since" ]] && return 0
    sleep 1
  done
  return 1
}

registered=0
if launchctl print "$JOB" >/dev/null 2>&1 && [[ -x "$DEST/Contents/MacOS/Macodo" ]]; then
  registered=1
  "$DEST/Contents/MacOS/Macodo" --unregister-agent
  wait_gone || echo "警告: launchd のジョブが消えません" >&2
fi

if pgrep -xq Macodo; then
  osascript -e 'quit app "Macodo"' >/dev/null 2>&1 || true
  for _ in {1..20}; do pgrep -xq Macodo || break; sleep 0.25; done
fi
if [[ -e "$DEST" ]]; then
  trash "$DEST"
fi
ditto "$SRC" "$DEST"
echo "==> $DEST"

if (( registered )); then
  for attempt in 1 2; do
    since=$(date +%s)
    "$DEST/Contents/MacOS/Macodo" --register-agent
    if wait_started "$since"; then
      echo "==> 自動起動を登録し直し、新しいデーモンで記録を再開しました"
      exit 0
    fi
    echo "デーモンが起動しません（起動条件のずれ）。古い条件が無効になるのを待って登録し直します（$attempt 回目）" >&2
    "$DEST/Contents/MacOS/Macodo" --unregister-agent
    wait_gone || true
    sleep 35
  done
  echo "エラー: デーモンが起動しません。/usr/bin/log show --last 5m --predicate 'process == \"kernel\" AND eventMessage CONTAINS \"macodo\"' を確認してください" >&2
  exit 1
fi
