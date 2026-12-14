#!/bin/zsh
# build/Macodo.app を /Applications に入れる（既存のものはゴミ箱へ）。
# 自動起動が登録済みなら、入れ替えの前に解除し、入れ替えたあとに登録し直す。
#
#   scripts/build-app.sh && scripts/install-app.sh
#
# なぜ解除してから入れ替えるか:
#   SMAppService のデーモンには、登録時の署名にもとづく起動制約（Launch Constraint）が付く。
#   登録したままバイナリを置き換えると、古い制約が残って OS_REASON_CODESIGNING で起動できなくなることがある
#   （docs/PLATFORM-NOTES.md）。
set -euo pipefail

ROOT=${0:A:h:h}
SRC=$ROOT/build/Macodo.app
DEST=/Applications/Macodo.app
JOB="gui/$(id -u)/app.macodo.agent"

[[ -d "$SRC" ]] || { echo "先に scripts/build-app.sh を実行してください" >&2; exit 1; }

wait_gone() { for _ in {1..30}; do launchctl print "$JOB" >/dev/null 2>&1 || return 0; sleep 1; done; return 1; }
wait_running() { for _ in {1..40}; do launchctl print "$JOB" 2>/dev/null | grep -qE '^\s+pid = ' && return 0; sleep 1; done; return 1; }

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
    "$DEST/Contents/MacOS/Macodo" --register-agent
    if wait_running; then
      echo "==> 自動起動を登録し直し、新しいデーモンで記録を再開しました"
      exit 0
    fi
    echo "デーモンが起動しないので登録し直します（$attempt 回目）" >&2
    "$DEST/Contents/MacOS/Macodo" --unregister-agent
    wait_gone || true
  done
  echo "エラー: デーモンが起動しません。log show --predicate 'process == \"kernel\" AND eventMessage CONTAINS \"macodod\"' を確認してください" >&2
  exit 1
fi
