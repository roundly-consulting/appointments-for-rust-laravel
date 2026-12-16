//! The crate follows the package rules.

const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn runtime_dependencies_follow_the_policy() {
    // Named exceptions inherited from the twins it builds on: `rsa` (D9, key generation only) comes in
    // through contacts' crypto, `image` (D10) and its `simd-adler32` through reviews' media library.
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(
        DIR,
        &["sha3", "async-trait", "rsa", "p384", "p521", "image", "simd-adler32"],
    );
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn the_crate_ships_no_language_files() {
    // The PHP twin has none: its messages are English exception texts.
    assert!(!std::path::Path::new(DIR).join("resources/lang").exists());
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, 11);
}
