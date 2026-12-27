/// The Lean version leap targets, from its one source, `leap/lean-meta/lean-toolchain` (`leanprover/lean4:vX.Y.Z`), as
/// the crate's environment: LEAN_TOOLCHAIN, LEAN_VERSION (X.Y.Z), LEAN_VERSION_MAJOR, _MINOR and _PATCH, LEAN_ELAN (elan's
/// directory of the toolchain) and LEAN_GITHASH (the toolchain's `lean --githash`). Returns LEAN_ELAN.
fn lean_version(file: &std::path::Path) -> String {
    println!("cargo:rerun-if-changed={}", file.display());
    let toolchain = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display())).trim().to_string();
    let version = toolchain.strip_prefix("leanprover/lean4:v").unwrap_or_else(|| panic!("{}: not leanprover/lean4:vX.Y.Z", file.display())).to_string();
    let parts: Vec<&str> = version.split('.').collect();
    assert!(parts.len() == 3 && parts.iter().all(|p| p.parse::<u64>().is_ok()), "{}: not a Lean release X.Y.Z: {version}", file.display());
    let elan = format!("leanprover--lean4---v{version}");
    let githash = if std::env::var_os("CARGO_FEATURE_HOST").is_some() {
        let lean = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".elan/toolchains").join(&elan).join("bin/lean");
        let git = std::process::Command::new(&lean).arg("--githash").output().unwrap_or_else(|e| panic!("{}: {e}", lean.display()));
        assert!(git.status.success(), "{} --githash failed", lean.display());
        println!("cargo:rerun-if-changed={}", lean.display());
        String::from_utf8(git.stdout).unwrap().trim().to_string()
    } else {
        // Paired with the host-prepared data. Cross compilation never invokes a target Lean executable.
        match version.as_str() {
            "4.37.0" => "8ace68f13a4e75a6379035dc8cb6366221ca8c1d".to_owned(),
            _ => panic!("no embedded snapshot version for Lean {version}"),
        }
    };
    for (name, value) in [("LEAN_TOOLCHAIN", toolchain.as_str()), ("LEAN_VERSION", version.as_str()), ("LEAN_VERSION_MAJOR", parts[0]),
        ("LEAN_VERSION_MINOR", parts[1]), ("LEAN_VERSION_PATCH", parts[2]), ("LEAN_ELAN", elan.as_str()), ("LEAN_GITHASH", githash.as_str())] {
        println!("cargo:rustc-env={name}={value}");
    }
    elan
}
