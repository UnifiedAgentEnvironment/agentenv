use std::env;
use std::path::PathBuf;
use std::process::Command;

fn git_output(manifest_dir: &str, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(manifest_dir)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn main() {
    println!("cargo:rerun-if-env-changed=AGENTENV_BUILD_HASH");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("Cargo provides CARGO_MANIFEST_DIR");
    let manifest_path = PathBuf::from(&manifest_dir);

    if let Some(head_path) = git_output(&manifest_dir, &["rev-parse", "--git-path", "HEAD"]) {
        let head_path = manifest_path.join(head_path);
        println!("cargo:rerun-if-changed={}", head_path.display());
    }
    if let Some(reference) = git_output(&manifest_dir, &["symbolic-ref", "--quiet", "HEAD"]) {
        if let Some(reference_path) =
            git_output(&manifest_dir, &["rev-parse", "--git-path", &reference])
        {
            println!(
                "cargo:rerun-if-changed={}",
                manifest_path.join(reference_path).display()
            );
        }
    }

    let revision = env::var("AGENTENV_BUILD_HASH")
        .or_else(|_| env::var("GITHUB_SHA"))
        .ok()
        .or_else(|| git_output(&manifest_dir, &["rev-parse", "HEAD"]))
        .unwrap_or_else(|| "unknown".to_owned());
    let short_revision: String = revision.trim().chars().take(7).collect();
    println!("cargo:rustc-env=AGENTENV_BUILD_HASH={short_revision}");
}
