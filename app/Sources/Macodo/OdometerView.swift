import SwiftUI

/// 生涯オドメーター（記録開始からの累計。SSD は出荷時からの値も出す）。
struct OdometerView: View {
    @Environment(DataStore.self) private var store

    private func lt(_ k: String) -> Double { store.lifetime[k] ?? 0 }

    var body: some View {
        let cols = [GridItem(.adaptive(minimum: 220), spacing: 14)]
        VStack(alignment: .leading, spacing: 18) {
            Text("記録を始めてからの累計").foregroundStyle(.secondary)
            Text("入力").font(.title3.bold())
            LazyVGrid(columns: cols, spacing: 14) {
                StatCard(title: "総打鍵数", value: Fmt.count(lt("input.keystrokes")), icon: "keyboard")
                StatCard(title: "クリック", value: Fmt.count(lt("input.clicks_left") + lt("input.clicks_right") + lt("input.clicks_other")),
                         icon: "cursorarrow.click", note: "左 \(Fmt.count(lt("input.clicks_left"))) / 右 \(Fmt.count(lt("input.clicks_right")))")
                StatCard(title: "カーソル移動距離", value: Fmt.distance(lt("input.cursor_m")), icon: "cursorarrow.motionlines")
                StatCard(title: "スクロール距離", value: Fmt.distance(lt("input.scroll_m") + lt("input.scroll_momentum_m")),
                         icon: "scroll", note: "うち慣性 \(Fmt.distance(lt("input.scroll_momentum_m")))")
                StatCard(title: "コピー / ペースト", value: "\(Fmt.count(lt("input.copy_count"))) / \(Fmt.count(lt("input.paste_count")))",
                         icon: "doc.on.clipboard")
                StatCard(title: "アプリ切り替え", value: Fmt.count(lt("apps.switches")), icon: "square.stack.3d.up",
                         note: "アプリの起動 \(Fmt.count(lt("apps.launches"))) 回")
                StatCard(title: "デスクトップの切り替え", value: Fmt.count(lt("spaces.switches")), icon: "rectangle.split.3x1")
                StatCard(title: "ダブルクリック", value: Fmt.count(lt("input.double_clicks")), icon: "cursorarrow.click.2",
                         note: "トリプルクリック \(Fmt.count(lt("input.triple_clicks")))")
            }
            Text("電力・ハードウェア").font(.title3.bold())
            LazyVGrid(columns: cols, spacing: 14) {
                StatCard(title: "消費電力量", value: Fmt.energy(lt("energy.system_j")), icon: "bolt",
                         note: "ACアダプタから \(Fmt.energy(lt("energy.adapter_j")))")
                StatCard(title: "ファン総回転数", value: Fmt.count(lt("fan.revolutions")) + " 回転", icon: "fan",
                         note: "稼働 \(Fmt.duration(lt("fan.running_s")))")
                StatCard(title: "フタの開閉", value: Fmt.count(lt("lid.open_count")) + " 回", icon: "laptopcomputer")
                StatCard(title: "ケーブルの抜き差し", value: Fmt.count(lt("power.plug_in_count")) + " 回", icon: "powerplug")
                StatCard(title: "スリープ", value: Fmt.count(lt("system.sleep_count")) + " 回", icon: "moon.zzz",
                         note: Fmt.duration(lt("system.sleep_s")))
                StatCard(title: "起きていた時間", value: Fmt.duration(lt("system.awake_s")), icon: "clock",
                         note: "使っていた \(Fmt.duration(lt("system.active_s")))")
                StatCard(title: "最長無再起動", value: store.longestUptime.map(Fmt.duration) ?? "—", icon: "arrow.clockwise")
                StatCard(title: "最高温度の記録", value: store.sensors.map(\.max).max().map { String(format: "%.1f ℃", $0) } ?? "—",
                         icon: "thermometer.sun",
                         note: store.sensors.max(by: { $0.max < $1.max }).map { "\($0.key)・\($0.maxAt.formatted(date: .abbreviated, time: .shortened))" })
                StatCard(title: "熱が高かった時間", value: Fmt.duration(lt("thermal.heavy_s") + lt("thermal.trapping_s") + lt("thermal.sleeping_s")),
                         icon: "thermometer.high")
            }
            Text("ストレージ・ネットワーク").font(.title3.bold())
            LazyVGrid(columns: cols, spacing: 14) {
                StatCard(title: "総通信量", value: Fmt.bytes(lt("net.rx_bytes") + lt("net.tx_bytes")), icon: "network",
                         note: "受信 \(Fmt.bytes(lt("net.rx_bytes"))) / 送信 \(Fmt.bytes(lt("net.tx_bytes")))")
                StatCard(title: "SSD 書き込み", value: Fmt.bytes(lt("disk.write_bytes")), icon: "internaldrive",
                         note: "読み込み \(Fmt.bytes(lt("disk.read_bytes")))")
                StatCard(title: "SSD 総書き込み（出荷時から）", value: store.latest["ssd.lifetime_written_bytes"].map(Fmt.bytes) ?? "—",
                         icon: "internaldrive.fill",
                         note: store.latest["ssd.percentage_used"].map { "寿命消費 \(Int($0)) %" })
                StatCard(title: "スワップ書き出し", value: Fmt.bytes(lt("mem.swapout_bytes")), icon: "memorychip")
            }
            Text("デバイス").font(.title3.bold())
            LazyVGrid(columns: cols, spacing: 14) {
                StatCard(title: "USB の抜き差し", value: Fmt.count(lt("usb.connect_count")) + " 回", icon: "cable.connector")
                StatCard(title: "外部ディスプレイ", value: Fmt.duration(lt("display.external_s")), icon: "display",
                         note: "接続 \(Fmt.count(lt("display.connect_count"))) 回")
                StatCard(title: "音声出力", value: Fmt.duration(lt("audio.playing_s")), icon: "speaker.wave.2")
                StatCard(title: "マイク", value: Fmt.duration(lt("mic.active_s")), icon: "mic")
                StatCard(title: "カメラ", value: Fmt.duration(lt("camera.active_s")), icon: "video")
            }
        }
    }
}
