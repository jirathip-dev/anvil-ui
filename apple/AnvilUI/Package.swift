// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "AnvilUI",
    platforms: [
        .iOS(.v18),
        .macOS(.v15),
    ],
    products: [
        .library(
            name: "AnvilUI",
            targets: ["AnvilUI"]
        ),
    ],
    dependencies: [
        .package(path: "../AnvilFFI"),
    ],
    targets: [
        .target(
            name: "AnvilUI",
            dependencies: [
                .product(name: "AnvilFFI", package: "AnvilFFI"),
            ],
            path: "Sources/AnvilUI"
        ),
        .testTarget(
            name: "AnvilUITests",
            dependencies: [
                "AnvilUI",
                .product(name: "AnvilFFI", package: "AnvilFFI"),
            ],
            path: "Tests/AnvilUITests"
        ),
    ]
)
