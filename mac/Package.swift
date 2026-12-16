// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "KeyboardWallpaper",
    platforms: [.macOS(.v13)],
    targets: [
        .executableTarget(name: "KeyboardWallpaper", path: "Sources/KeyboardWallpaper")
    ]
)
