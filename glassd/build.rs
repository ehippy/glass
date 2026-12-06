// A household's own plugins live outside this repo, in household/glassd/ beside it (a private
// checkout; see household.md). When it's there glassd is built with them (`cfg(household)`);
// a clone without one builds and tests as the public repo.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(household)");
    println!("cargo::rerun-if-changed=build.rs");
    // a household added after the first build: set GLASSD_HOUSEHOLD (any value) or touch build.rs
    println!("cargo::rerun-if-env-changed=GLASSD_HOUSEHOLD");
    if std::path::Path::new("../household/glassd/mod.rs").exists() {
        println!("cargo::rerun-if-changed=../household/glassd");
        println!("cargo::rustc-cfg=household");
    }
}
