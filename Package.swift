// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "SecretAgentPacer",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "PacerCore", targets: ["PacerCore"]),
        .executable(name: "SecretAgentPacer", targets: ["SecretAgentPacer"]),
    ],
    targets: [
        .target(
            name: "PacerCore",
            dependencies: ["CPacerFFI"],
            path: "Sources/PacerCore",
            linkerSettings: [
                .linkedFramework("Security"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("SystemConfiguration"),
            ]
        ),
        .executableTarget(
            name: "SecretAgentPacer",
            dependencies: ["PacerCore"],
            path: "Sources/SecretAgentPacer",
            exclude: ["Resources", "Entitlements"]
        ),
        .testTarget(
            name: "PacerCoreTests",
            dependencies: ["PacerCore"],
            path: "Tests/PacerCoreTests"
        ),
        .binaryTarget(
            name: "CPacerFFI",
            path: "build/PacerFFI.xcframework"
        ),
    ]
)
