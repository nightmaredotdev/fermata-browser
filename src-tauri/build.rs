fn main() {
    // The exe icon (resource 1, see still.rc).
    embed_resource::compile("still.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("could not compile still.rc");
    // Common Controls 6, which the address box needs for its placeholder text. The
    // linker writes the manifest itself, so there is no manifest file to maintain.
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' \
         name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
         processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
