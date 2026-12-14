// 指定したプロセス名のウィンドウを一覧する（画面を見られないエージェントの確認用）。
//   swift scripts/list-windows.swift Macodo
// 画面収録の権限は要らない（ウィンドウ名は取れないが、所有者・大きさ・位置は取れる）。
import CoreGraphics
import Foundation

let target = CommandLine.arguments.dropFirst().first ?? "Macodo"
let list = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
var n = 0
for w in list where (w[kCGWindowOwnerName as String] as? String) == target {
    let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let layer = w[kCGWindowLayer as String] as? Int ?? -1
    let onscreen = w[kCGWindowIsOnscreen as String] as? Bool ?? false
    print("layer=\(layer) onscreen=\(onscreen) size=\(b["Width"] ?? 0)x\(b["Height"] ?? 0) origin=(\(b["X"] ?? 0), \(b["Y"] ?? 0))")
    n += 1
}
print("\(n) window(s) for \(target)")
