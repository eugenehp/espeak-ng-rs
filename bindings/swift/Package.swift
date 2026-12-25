// swift-tools-version:5.9
//
// Links libespeak_ng_rs, built from ../c (`cargo build --release -p
// espeak-ng-ffi` in bindings/). Set ESPEAK_NG_RS_LIB_DIR to link a copy kept
// elsewhere; by default the package looks in ../target/release.
import Foundation
import PackageDescription

let libDir = ProcessInfo.processInfo.environment["ESPEAK_NG_RS_LIB_DIR"]
    ?? URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../target/release").standardized.path

let package = Package(
    name: "EspeakNg",
    platforms: [.macOS(.v11), .iOS(.v14)],
    products: [.library(name: "EspeakNg", targets: ["EspeakNg"])],
    targets: [
        .systemLibrary(name: "CEspeakNgRs", path: "Sources/CEspeakNgRs"),
        .target(
            name: "EspeakNg",
            dependencies: ["CEspeakNgRs"],
            linkerSettings: [.unsafeFlags(["-L", libDir, "-Xlinker", "-rpath", "-Xlinker", libDir])]
        ),
        .testTarget(name: "EspeakNgTests", dependencies: ["EspeakNg"]),
    ]
)
