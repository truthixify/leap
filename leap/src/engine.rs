mod build;
mod cli;
mod launch;
mod lsp;
mod shared;
mod elab;
mod env;
mod expr;
mod branch_terms;
mod instr;
mod info;
mod ingest;
mod json;
mod kernel;
mod known;
mod lean_map;
mod level;
mod modules;
mod name;
mod parse;
mod core;
mod pp;
mod pretty;
mod tactic_dump;
mod record;
mod record_bin;
mod stack;
mod syntax;
mod term;
mod units;

/// Load the environment snapshot and its elaboration data.
pub(crate) fn load(env_dir: &str) -> meta::Meta {
    load_from(std::path::Path::new(env_dir), None)
}

/// Like [`load`], resolving lazy `.oleap` dependency artifacts against `artifacts_dir`.
pub(crate) fn load_with_artifacts(env_dir: &str, artifacts_dir: &std::path::Path) -> meta::Meta {
    load_from(std::path::Path::new(env_dir), Some(artifacts_dir))
}

fn load_from(dir: &std::path::Path, artifacts_dir: Option<&std::path::Path>) -> meta::Meta {
    let (st, env, stamp) = env::load_in(dir, artifacts_dir);
    init_meta(st, env, info::Info::read(dir, stamp))
}

#[cfg(feature = "embedded")]
fn load_pinned(dir: &std::path::Path) -> Result<meta::Meta, String> {
    let (st, env, stamp) = env::load_in(dir, None);
    let info = info::Info::read_pinned(dir, stamp)?;
    Ok(init_meta(st, env, info))
}

fn init_meta(st: env::Store, env: env::Env, info: info::Info) -> meta::Meta {
    let data_names = st.names.len() as u32;
    let mut m = meta::Meta::new(st, env, info);
    m.data_names = data_names;
    m.initialize_instance_view();
    m.st.set_checkpoint();
    m
}

fn snapshot_file(path: &std::path::Path) -> std::io::Result<std::sync::Arc<std::fs::File>> {
    #[cfg(feature = "embedded")]
    if embedded::isolated() { return embedded::pinned(path); }
    std::fs::File::open(path).map(std::sync::Arc::new)
}

fn snapshot_read(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    #[cfg(feature = "embedded")]
    if embedded::isolated() { return embedded::bytes(path); }
    std::fs::read(path)
}

fn embedded_session() -> bool {
    #[cfg(feature = "embedded")]
    { embedded::isolated() }
    #[cfg(not(feature = "embedded"))]
    { false }
}
