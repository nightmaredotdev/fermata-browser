use std::{env, fs, path::Path};

use oxc::{
    allocator::Allocator,
    codegen::{Codegen, CodegenOptions, CommentOptions},
    mangler::MangleOptions,
    minifier::{CompressOptions, Minifier, MinifierOptions},
    parser::Parser,
    span::SourceType,
};

fn main() {
    // The exe icon (resource 1, see fermata.rc).
    embed_resource::compile("fermata.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("could not compile fermata.rc");
    // Common Controls 6, which the address box needs for its placeholder text. The
    // linker writes the manifest itself, so there is no manifest file to maintain.
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' \
         name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
         processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );

    // Page scripts are kept in the exe as text and every page reads (and keeps) them,
    // so the exe gets compacted copies: no comments or spaces, short local names. The
    // readable sources in src/ are what to edit.
    let out = env::var("OUT_DIR").expect("OUT_DIR is set by Cargo");
    for name in [
        "consent.js",
        "youtube.js",
        "referrer.js",
        "media.js",
        "copy.js",
        "typed.js",
    ] {
        let source = read(name);
        fs::write(
            Path::new(&out).join(name),
            compact(&source, SourceType::script()),
        )
        .unwrap();
    }
    // fill.js is a single arrow function that Fermata calls with the login. A lone
    // expression would be dropped as unused, so it is compacted as a default export,
    // which is then cut off again.
    let source = format!("export default {}", read("fill.js").trim());
    let compacted = compact(&source, SourceType::mjs());
    let function = compacted
        .trim_end()
        .strip_prefix("export default")
        .and_then(|rest| rest.strip_suffix(';'))
        .expect("fill.js compacts to one exported function");
    fs::write(Path::new(&out).join("fill.js"), function.trim()).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=fermata.rc");
    println!("cargo:rerun-if-changed=icons");
}

fn read(name: &str) -> String {
    let path = Path::new("src").join(name);
    println!("cargo:rerun-if-changed={}", path.display());
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn compact(source: &str, kind: SourceType) -> String {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    assert!(
        parsed.diagnostics.is_empty(),
        "the page script does not parse: {:?}",
        parsed.diagnostics
    );
    let mut program = parsed.program;
    let options = MinifierOptions {
        mangle: Some(MangleOptions::default()),
        mangle_properties: None,
        compress: Some(CompressOptions::smallest()),
    };
    let minified = Minifier::new(options).minify(&allocator, &mut program);
    let code = Codegen::new()
        .with_options(CodegenOptions {
            minify: true,
            comments: CommentOptions::disabled(),
            ..CodegenOptions::default()
        })
        .with_scoping(minified.scoping)
        .build(&program)
        .code;
    // The compacted script must still be valid JavaScript.
    let check = Allocator::default();
    assert!(Parser::new(&check, &code, kind)
        .parse()
        .diagnostics
        .is_empty());
    code
}
