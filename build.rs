//! Puts the phone-reminder Worker's source into the binary, for `kb remind push init`, and the
//! release's version number.
use std::fmt::Write;
use std::path::Path;

/// Not part of the source: a checkout may have installed or built these in place.
const SKIPPED: &[&str] = &[
    "node_modules",
    ".wrangler",
    ".dev.vars",
    "pnpm-lock.yaml",
    "worker-configuration.d.ts",
    "__pycache__",
];

/// A folder's files in name order, then its folders: the order the source is fingerprinted in.
fn walk(root: &Path, dir: &Path, out: &mut String) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("the Worker source")
        .flatten()
        .collect();
    entries.retain(|entry| !SKIPPED.contains(&entry.file_name().to_string_lossy().as_ref()));
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries.iter().filter(|entry| !entry.path().is_dir()) {
        let path = entry.path();
        let name = path
            .strip_prefix(root)
            .expect("inside the source")
            .to_string_lossy()
            .replace('\\', "/");
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(
            out,
            "    ({name:?}, include_bytes!({:?})),",
            path.display().to_string()
        )
        .expect("a string");
    }
    for entry in entries.iter().filter(|entry| entry.path().is_dir()) {
        walk(root, &entry.path(), out);
    }
}

/// release-please bumps this number in pyproject.toml and tags the release with it.
fn version(manifest: &Path) {
    let path = manifest.join("pyproject.toml");
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(&path).expect("pyproject.toml");
    let version = text
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.split('"').next())
        .expect("a version in pyproject.toml");
    println!("cargo:rustc-env=KB_VERSION={version}");
}

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
    version(Path::new(&manifest));
    let source = Path::new(&manifest).join("pkb_cli/templates/worker");
    let mut out = String::from("pub const WORKER: &[(&str, &[u8])] = &[\n");
    walk(&source, &source, &mut out);
    out.push_str("];\n");
    let target = Path::new(&std::env::var("OUT_DIR").expect("set by cargo")).join("worker.rs");
    std::fs::write(target, out).expect("writing the list");
}
