// Lets a plain `cargo build` link the extension on macOS (Python's symbols
// resolve when the interpreter loads it); maturin does this by itself.
fn main() {
    pyo3_build_config::add_extension_module_link_args();
}
