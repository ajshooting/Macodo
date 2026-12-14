#!/bin/zsh
# macodod に署名する。
#
# 自己署名のコード署名証明書（作り方は docs/DISTRIBUTION.md）があればそれで署名する。
# こうすると、ビルドし直しても入力監視の許可が外れない。無ければ ad-hoc で署名する
# （この場合、ビルドのたびに許可を付け直すことになる）。
#
#   scripts/sign-dev.sh [バイナリ]      既定: target/release/macodod
#   MACODO_SIGN_IDENTITY=... で証明書名を変えられる（既定: "Macodo Local Signing"）
set -euo pipefail

BIN=${1:-target/release/macodod}
IDENTITY=${MACODO_SIGN_IDENTITY:-"Macodo Local Signing"}
# バンドル ID / LaunchAgent のラベルが決まったらここも合わせる（docs/DECISIONS.md の未決定事項）
IDENTIFIER=${MACODO_SIGN_IDENTIFIER:-"app.macodo.agent"}

if [[ ! -f "$BIN" ]]; then
  echo "バイナリがありません: $BIN（先に cargo build --release -p macodod）" >&2
  exit 1
fi

if security find-identity -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
  codesign --force --options runtime --identifier "$IDENTIFIER" --sign "$IDENTITY" "$BIN"
  echo "署名しました: $IDENTITY"
else
  echo "証明書 \"$IDENTITY\" が見つからないので ad-hoc で署名します（入力監視の許可はビルドのたびに外れます）" >&2
  codesign --force --identifier "$IDENTIFIER" --sign - "$BIN"
fi
codesign --display --verbose=2 "$BIN" 2>&1 | grep -E "^(Identifier|Authority|Signature|TeamIdentifier)" || true
