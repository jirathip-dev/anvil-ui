// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "AnvilFFI",
    platforms: [
        .iOS(.v18),
        .macOS(.v15),
    ],
    products: [
        .library(
            name: "AnvilFFI",
            targets: ["AnvilFFI"]
        ),
    ],
    targets: [
        .binaryTarget(
            name: "AnvilFFIRust",
            path: "AnvilFFIRust.xcframework"
        ),
        .target(
            name: "AnvilFFI",
            dependencies: ["AnvilFFIRust"],
            path: "Sources/AnvilFFI",
            linkerSettings: [
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
            ]
        ),
    ]
)
