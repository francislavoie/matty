//! Joins each language's Fluent files under `locales/<tag>/` into one
//! resource, `$OUT_DIR/locales/<tag>.ftl`, for `i18n` to include. One file
//! per area keeps parallel work from touching the same file. Also records
//! what About Matty says about the build ([`build_info`]).

use std::path::Path;
use std::process::Command;

#[path = "src/lockfile.rs"]
mod lockfile;

fn main() {
    pdf_viewer();
    join_locales();
    build_info();
}

/// Sets `pdf` where PDFs open in Matty, the targets that depend on
/// `blood-pdf-gpui` in Cargo.toml.
fn pdf_viewer() {
    println!("cargo:rustc-check-cfg=cfg(pdf)");
    let target = |part: &str| std::env::var(format!("CARGO_CFG_TARGET_{part}")).unwrap_or_default();
    let built = match target("OS").as_str() {
        "macos" | "linux" => matches!(target("ARCH").as_str(), "x86_64" | "aarch64"),
        "windows" => target("ARCH") == "x86_64",
        _ => false,
    };
    if built {
        println!("cargo:rustc-cfg=pdf");
    }
}

fn join_locales() {
    println!("cargo:rerun-if-changed=locales");
    let out = Path::new(&std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("locales");
    std::fs::create_dir_all(&out).expect("create the joined locales folder");
    let languages = std::fs::read_dir("locales").expect("read locales/");
    for language in languages.flatten() {
        if !language.path().is_dir() {
            continue;
        }
        let mut files: Vec<_> = std::fs::read_dir(language.path())
            .expect("read a language's folder")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "ftl"))
            .collect();
        files.sort();
        let mut joined = String::new();
        for file in files {
            joined.push_str(&std::fs::read_to_string(&file).expect("read a Fluent file"));
            joined.push('\n');
        }
        let mut name = language.file_name();
        name.push(".ftl");
        std::fs::write(out.join(name), joined).expect("write the joined Fluent file");
    }
}

/// The commit a build comes from and its date, and the GPUI and gpuicn it
/// links, as `MATTY_BUILD_*` for `about.rs`; empty when unknown.
/// `MATTY_COMMIT` and `MATTY_BUILD_DATE` override git, for builds from a
/// source tarball. Only optimized builds ask git: in a debug build every
/// commit would rebuild this crate.
fn build_info() {
    println!("cargo:rerun-if-env-changed=MATTY_COMMIT");
    println!("cargo:rerun-if-env-changed=MATTY_BUILD_DATE");
    let given = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    };
    let mut commit = given("MATTY_COMMIT");
    let mut date = given("MATTY_BUILD_DATE");
    if std::env::var("PROFILE").as_deref() == Ok("release") && (commit.is_none() || date.is_none())
    {
        commit = commit.or_else(|| git(&["rev-parse", "--short=10", "HEAD"]));
        date = date.or_else(|| git(&["show", "-s", "--format=%cs", "HEAD"]));
        rerun_on_head();
    }
    println!(
        "cargo:rustc-env=MATTY_BUILD_COMMIT={}",
        commit.unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=MATTY_BUILD_DATE={}",
        date.unwrap_or_default()
    );

    let lock = Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"))
        .join("../../Cargo.lock");
    println!("cargo:rerun-if-changed={}", lock.display());
    let lock = std::fs::read_to_string(lock).unwrap_or_default();
    println!(
        "cargo:rustc-env=MATTY_BUILD_GPUI={}",
        lockfile::locked(&lock, "gpui").unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=MATTY_BUILD_GPUICN={}",
        lockfile::locked(&lock, "gpuicn").unwrap_or_default()
    );
}

/// What `git args` prints, trimmed, when it succeeds.
fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_owned())
}

/// Runs this script again when HEAD moves: a checkout, or a commit on the
/// branch checked out.
fn rerun_on_head() {
    let Some(dir) = git(&["rev-parse", "--git-dir"]) else {
        return;
    };
    let head = Path::new(&dir).join("HEAD");
    println!("cargo:rerun-if-changed={}", head.display());
    let Some(common) = git(&["rev-parse", "--git-common-dir"]) else {
        return;
    };
    if let Some(branch) = std::fs::read_to_string(&head)
        .ok()
        .and_then(|head| Some(head.strip_prefix("ref: ")?.trim().to_owned()))
    {
        println!(
            "cargo:rerun-if-changed={}",
            Path::new(&common).join(branch).display()
        );
    }
    println!(
        "cargo:rerun-if-changed={}",
        Path::new(&common).join("packed-refs").display()
    );
}
