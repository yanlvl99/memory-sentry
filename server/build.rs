// Embeds the CI build commit so the dashboard can tell two builds of the
// same version apart. Only GITHUB_SHA counts: a local build embeds empty,
// which the dashboard treats as "commit unknown" (no same-version update,
// no hash in Copy versions), and there is no git state to watch.

fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let commit = std::env::var("GITHUB_SHA")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let commit = if commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        commit
    } else {
        String::new()
    };
    println!("cargo:rustc-env=MSS_BUILD_COMMIT={commit}");
}
