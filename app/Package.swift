// swift-tools-version: 6.0
// Macodo のダッシュボード（メニューバー + ウィンドウ）。
// 外部パッケージは使わない（SwiftUI / Swift Charts / システムの SQLite3 だけ）。
// .app への組み立ては ../scripts/build-app.sh。
import PackageDescription

let package = Package(
    name: "Macodo",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "Macodo",
            path: "Sources/Macodo",
            linkerSettings: [.linkedLibrary("sqlite3")]
        ),
    ],
    swiftLanguageModes: [.v5]
)
