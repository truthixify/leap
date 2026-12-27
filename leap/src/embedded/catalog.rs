//! Validate files from the trusted exporter before using the fast snapshot readers.
use super::{Cancellation, Environment, LEAN, REVISION, Status};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::SystemTime};

#[derive(Debug)]
struct Entry {
    file: Arc<fs::File>,
    bytes: u64,
    modified: SystemTime,
    data: Option<Vec<u8>>,
}

/// The package is immutable throughout its lifetime. Rename or replacement
/// of a path cannot substitute another file after digest verification.
#[derive(Debug, Default)]
pub(super) struct Package(BTreeMap<PathBuf, Entry>);
impl Package {
    pub(super) fn file(&self, path: &Path) -> std::io::Result<Arc<fs::File>> {
        self.0
            .get(path)
            .map(|e| e.file.clone())
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }
    pub(super) fn read(&self, path: &Path) -> std::io::Result<&[u8]> {
        self.0
            .get(path)
            .and_then(|e| e.data.as_deref())
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }
    pub(super) fn unchanged(&self) -> bool {
        self.0.values().all(|e| {
            e.file
                .metadata()
                .is_ok_and(|m| m.len() == e.bytes && m.modified().is_ok_and(|t| t == e.modified))
        })
    }
}

const FILES: &[&str] = &[
    "parse.jsonl",
    "snap/const_index.bin",
    "snap/consts.bin",
    "snap/dups.bin",
    "snap/elab.bin",
    "snap/env.bin",
    "snap/export-format",
    "snap/imports.txt",
    "snap/info.bin",
    "snap/inst.bin",
    "snap/modules.bin",
    "snap/modules.txt",
    "snap/name_depth.bin",
    "snap/name_nodes.bin",
    "snap/name_table.bin",
    "snap/nodes.bin",
    "snap/simp.bin",
    "snap/stamp.bin",
    "snap/structural.bin",
    "snap/sym_bytes.bin",
    "snap/sym_end.bin",
    "snap/sym_table.bin",
    "snap/table.bin",
    "snap/visibility.jsonl",
    "snap/wf.bin",
];

#[derive(Debug)]
pub struct OpenError(pub Status, pub String);

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.0, self.1)
    }
}
impl std::error::Error for OpenError {}

impl From<std::io::Error> for OpenError {
    fn from(e: std::io::Error) -> Self {
        Self(Status::Incompatible, e.to_string())
    }
}

impl Environment {
    /// Supply the expected digest separately from an immutable, trusted package.
    /// A digest provided by an untrusted source does not establish provenance.
    pub fn open(
        root: &Path,
        allowed: Vec<String>,
        expected: &str,
        cancel: &Cancellation,
        timeout: Duration,
    ) -> Result<Self, OpenError> {
        let start = Instant::now();
        let check = || {
            if cancel.requested() {
                return Err(OpenError(
                    Status::Cancelled,
                    "cancelled while opening".into(),
                ));
            }
            if start.elapsed() >= timeout {
                return Err(OpenError(
                    Status::Limit,
                    "environment deadline exceeded".into(),
                ));
            }
            Ok(())
        };
        check()?;
        let incompatible = |s: &str| OpenError(Status::Incompatible, s.to_owned());
        if !cfg!(all(target_endian = "little", target_pointer_width = "64")) {
            return Err(incompatible(
                "snapshot requires a 64-bit little-endian target",
            ));
        }
        let root = root.canonicalize()?;
        if !root.join("snap").symlink_metadata()?.is_dir() {
            return Err(incompatible("missing snapshot directory"));
        }
        for item in fs::read_dir(root.join("snap"))? {
            let name = item?
                .file_name()
                .into_string()
                .map_err(|_| incompatible("invalid package name"))?;
            if !FILES.contains(&format!("snap/{name}").as_str()) {
                return Err(incompatible("unexpected snapshot file"));
            }
        }
        let mut hash = Sha256::new();
        hash.update(format!("leap-source-1\n{LEAN}\n{REVISION}\n"));
        let mut buffer = vec![0_u8; 256 * 1024];
        let mut bytes = 0u64;
        let mut copied = 0u64;
        let mut package = Package::default();
        for &name in FILES {
            check()?;
            let path = root.join(name);
            let meta = path.symlink_metadata()?;
            bytes = bytes.saturating_add(meta.len());
            if !meta.is_file() || bytes > 768 << 20 {
                return Err(incompatible("invalid package size or file type"));
            }
            hash.update(name.as_bytes());
            hash.update([0]);
            hash.update(meta.len().to_le_bytes());
            let mut f = fs::File::open(&path)?;
            let actual = f.metadata()?;
            if !actual.is_file() || actual.len() != meta.len() {
                return Err(incompatible("snapshot changed while opening"));
            }
            let modified = actual.modified()?;
            let mut data = if matches!(
                name,
                "parse.jsonl"
                    | "snap/consts.bin"
                    | "snap/dups.bin"
                    | "snap/env.bin"
                    | "snap/export-format"
                    | "snap/imports.txt"
                    | "snap/modules.bin"
                    | "snap/modules.txt"
                    | "snap/stamp.bin"
                    | "snap/structural.bin"
                    | "snap/visibility.jsonl"
                    | "snap/wf.bin"
            ) {
                copied += actual.len();
                if copied > 64 << 20 {
                    return Err(incompatible("package metadata limit"));
                }
                Some(Vec::with_capacity(actual.len() as usize))
            } else {
                None
            };
            let mut remaining = meta.len();
            while remaining > 0 {
                check()?;
                let n = buffer.len().min(remaining as usize);
                f.read_exact(&mut buffer[..n])?;
                hash.update(&buffer[..n]);
                if let Some(buf) = data.as_mut() {
                    buf.extend_from_slice(&buffer[..n]);
                }
                remaining -= n as u64;
            }
            package.0.insert(
                path,
                Entry {
                    file: Arc::new(f),
                    bytes: actual.len(),
                    modified,
                    data,
                },
            );
        }
        check()?;
        let digest = format!("{:x}", hash.finalize());
        if digest != expected {
            return Err(incompatible("snapshot digest or Lean version mismatch"));
        }
        if !package.unchanged() {
            return Err(incompatible("package changed during validation"));
        }
        let text = |path: &str| {
            std::str::from_utf8(package.read(&root.join(path))?)
                .map_err(|_| incompatible("invalid text asset"))
        };
        let modules = text("snap/modules.txt")?;
        let count = modules.lines().count();
        if text("snap/imports.txt")?.lines().count() != count
            || text("snap/visibility.jsonl")?.lines().count() != count
            || package.read(&root.join("snap/stamp.bin"))?.len() != 8
        {
            return Err(incompatible("module files do not agree"));
        }
        let mut builtin = false;
        for line in text("parse.jsonl")?.lines() {
            check()?;
            let row: serde_json::Value =
                serde_json::from_str(line).map_err(|_| incompatible("invalid parser metadata"))?;
            if let Some(value) = row.get("builtin") {
                if builtin || !value["inits"].is_array() {
                    return Err(incompatible("invalid parser initializers"));
                }
                builtin = true;
            } else if !row["module"].is_array()
                || !row["imports"].is_array()
                || !row["entries"].is_array()
            {
                return Err(incompatible("invalid parser module"));
            }
        }
        if !builtin {
            return Err(incompatible("missing parser initializers"));
        }
        for needed in [
            "Init",
            "Lean.Parser.Extension",
            "Lean.Parser",
            "Lean.Meta.Tactic.Grind.Parser",
        ] {
            if !modules.lines().any(|m| m == needed) {
                return Err(incompatible(&format!("missing parser dependency {needed}")));
            }
        }
        let mut version = [0; 4];
        package
            .read(&root.join("snap/consts.bin"))?
            .read_exact(&mut version)?;
        if u32::from_le_bytes(version) != crate::info::CONSTS_FORMAT {
            return Err(incompatible("wrong constant record format"));
        }
        Ok(Self {
            package: Arc::new(package),
            root,
            allowed,
            digest,
            bytes,
        })
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}
