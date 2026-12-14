#!/bin/zsh
# build/Macodo.app を /Applications に入れる（既存のものはゴミ箱へ）。
# 自動起動が登録済みなら、デーモンを新しいバイナリで起動し直す。
#
#   scripts/build-app.sh && scripts/install-app.sh
#
# 注意: ad-hoc 署名だと、入れ替えるたびに macodod の入力監視の許可が外れる
#       （自己署名の証明書で署名すれば保たれる。docs/DISTRIBUTION.md）。
set -euo pipefail

ROOT=${0:A:h:h}
SRC=$ROOT/build/Macodo.app
DEST=/Applications/Macodo.app
LABEL=app.macodo.agent

[[ -d "$SRC" ]] || { echo "先に scripts/build-app.sh を実行してください" >&2; exit 1; }

if pgrep -xq Macodo; then
  osascript -e 'quit app "Macodo"' >/dev/null 2>&1 || true
  for _ in {1..20}; do pgrep -xq Macodo || break; sleep 0.25; done
fi
if [[ -e "$DEST" ]]; then
  trash "$DEST"
fi
ditto "$SRC" "$DEST"
echo "==> $DEST"

# 自動起動が登録済みなら、登録し直す。
# SMAppService は登録時の署名で「起動してよいデーモン」を決める（Launch Constraint）ので、
# 署名やバイナリが変わったまま kickstart すると OS_REASON_CODESIGNING で起動できなくなる。
if launchctl print "gui/$(id -u)/$LABEL" >/dev/null 2>&1; then
  "$DEST/Contents/MacOS/Macodo" --unregister-agent
  sleep 1
  "$DEST/Contents/MacOS/Macodo" --register-agent
  echo "==> 自動起動を登録し直し、新しいデーモンで記録を再開しました"
fi
