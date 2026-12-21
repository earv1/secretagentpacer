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
            path: "Sources/PacerCore"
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
            path: "Tests/PacerCoreTests",
            resources: [.copy("Fixtures")]
        ),
    ]
)
