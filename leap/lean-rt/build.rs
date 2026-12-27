//! Links libuv 1.48 as stock Lean links it: the static library of the pinned toolchain, copied alone into the build's
//! output directory so that the toolchain's other libraries stay off the search path.
use std::path::PathBuf;

fn main() {
    let elan = lean_version(std::path::Path::new("../lean-meta/lean-toolchain"));
    println!("cargo:rustc-env=LEAN_TARGET={}", std::env::var("TARGET").unwrap());
    if std::env::var_os("CARGO_FEATURE_HOST").is_none() {
        prepared_src_hash();
        return;
    }
    let home = std::env::var("HOME").unwrap();
    let tc = PathBuf::from(home).join(".elan/toolchains").join(elan);
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    let uv = tc.join("lib/libuv.a");
    std::fs::copy(&uv, out.join("libuv.a")).unwrap_or_else(|e| panic!("{}: {e}", uv.display()));

    // Link stock Lean's CaDiCaL C++ binding (`cadical.cpp.o` from `libleanrt.a`) and `libcadical.a`
    // against leap's C ABI (`capi.rs`), keeping `cadical.cpp.o` whole so `dlsym` resolves every `lean_cadical_*`.
    let leanrt = tc.join("lib/lean/libleanrt.a");
    let cadical_o = out.join("cadical.cpp.o");
    let st = std::process::Command::new("ar").args(["x", leanrt.to_str().unwrap(), "cadical.cpp.o"]).current_dir(&out).status()
        .unwrap_or_else(|e| panic!("ar x cadical.cpp.o: {e}"));
    assert!(st.success() && cadical_o.is_file(), "extracting cadical.cpp.o from {}", leanrt.display());
    let glue_a = out.join("libcadical_glue.a");
    let _ = std::fs::remove_file(&glue_a);
    let st = std::process::Command::new("ar").args(["rcs", glue_a.to_str().unwrap(), "cadical.cpp.o"]).current_dir(&out).status()
        .unwrap_or_else(|e| panic!("ar rcs libcadical_glue.a: {e}"));
    assert!(st.success(), "archiving libcadical_glue.a");

    for (src_rel, dst_name) in [
        ("lib/lean/libcadical.a", "libcadical.a"),
        ("lib/libc++.a", "libc++.a"),
        ("lib/libc++abi.a", "libc++abi.a"),
    ] {
        let src = tc.join(src_rel);
        std::fs::copy(&src, out.join(dst_name)).unwrap_or_else(|e| panic!("{}: {e}", src.display()));
        println!("cargo:rerun-if-changed={}", src.display());
    }

    println!("cargo:rustc-link-search=native={}", out.display());
    // rust-lld, which links on x86-64, takes a symbol from an archive wherever the archive is. GNU ld, which links on
    // aarch64, only from one after its use: there libuv, which leap-sys uses too, whose archive comes after lean-rt's, is
    // linked whole, and the archives CaDiCaL's glue uses stay out of lean-rt's own, which comes before the glue, and
    // follow the glue in this order.
    let gnu_ld = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64";
    println!("cargo:rustc-link-lib=static{}=uv", if gnu_ld { ":+whole-archive" } else { "" });
    println!("cargo:rustc-link-lib=static:+whole-archive=cadical_glue");
    let unbundled = if gnu_ld { ":-bundle" } else { "" };
    println!("cargo:rustc-link-lib=static{unbundled}=cadical");
    println!("cargo:rustc-link-lib=static{unbundled}=c++");
    println!("cargo:rustc-link-lib=static{unbundled}=c++abi");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", uv.display());
    println!("cargo:rerun-if-changed={}", leanrt.display());
    prepared_src_hash();
}

/// Compile-time BLAKE3 digest of the interpreter preparation sources so [`prepared::open_prepared`]
/// does not embed or re-hash ~1.5 MiB of Rust source strings on every process start.
fn prepared_src_hash() {
    let mut h = blake3::Hasher::new();
    for file in ["src/prog.rs", "src/inline.rs", "src/ir.rs", "src/interp.rs", "src/prepared.rs", "src/view.rs", "src/views.rs"] {
        println!("cargo:rerun-if-changed={file}");
        let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("{file}: {e}"));
        h.update(&bytes);
    }
    println!("cargo:rustc-env=LEAP_PREPARED_SRC_HASH={}", h.finalize().to_hex());
}

include!("../toolchain.rs");
