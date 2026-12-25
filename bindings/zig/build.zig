//! Zig bindings for espeak-ng-rs through its C ABI.
//!
//! Links libespeak_ng_rs, built from ../c (`cargo build --release -p
//! espeak-ng-ffi` in bindings/). `-Dlib-dir=<path>` points at a copy kept
//! elsewhere; by default the build looks in ../target/release.
const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const lib_dir = b.option([]const u8, "lib-dir", "Directory holding libespeak_ng_rs") orelse
        b.pathFromRoot("../target/release");

    const mod = b.addModule("espeak_ng", .{
        .root_source_file = b.path("src/espeak_ng.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    mod.addIncludePath(b.path("../c/include"));
    mod.addLibraryPath(.{ .cwd_relative = lib_dir });
    mod.addRPath(.{ .cwd_relative = lib_dir });
    mod.linkSystemLibrary("espeak_ng_rs", .{});

    const tests = b.addTest(.{ .root_module = mod });
    const run_tests = b.addRunArtifact(tests);
    b.step("test", "Run the binding's tests").dependOn(&run_tests.step);
}
