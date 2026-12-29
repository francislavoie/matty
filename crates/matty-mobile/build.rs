//! How the phone app's library is linked.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // Android can read a compact form of the addresses it fills in when it
    // loads the library, from 6.0 on. Matty needs 7.0. Saves 0.7 MB.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo::rustc-link-arg-cdylib=-Wl,--pack-dyn-relocs=android");
    }
}
