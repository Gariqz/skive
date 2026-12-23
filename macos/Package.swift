// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "SkiveMac",
    platforms: [
        .macOS(.v13),
    ],
    products: [
        .executable(
            name: "Skive",
            targets: ["SkiveMac"]
        ),
    ],
    targets: [
        .executableTarget(
            name: "SkiveMac",
            path: "Sources/SkiveMac"
        ),
        .testTarget(
            name: "SkiveMacTests",
            dependencies: ["SkiveMac"],
            path: "Tests/SkiveMacTests"
        ),
    ]
)
