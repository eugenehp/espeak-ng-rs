// Give the shared library the name C programs expect to load: they link
// against libespeak-ng.so.1 / libespeak-ng.1.dylib, whatever the file is called
// when cargo writes it. On macOS the compatibility version matches
// libespeak-ng 1.5x (3.0.0), or dyld refuses to load it in its place.
fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") | Ok("freebsd") | Ok("android") => {
            println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,libespeak-ng.so.1");
        }
        Ok("macos") | Ok("ios") => {
            println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libespeak-ng.1.dylib");
            println!("cargo:rustc-cdylib-link-arg=-Wl,-compatibility_version,3.0.0");
            println!("cargo:rustc-cdylib-link-arg=-Wl,-current_version,3.53.0");
        }
        _ => {}
    }
}
