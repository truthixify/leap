//! In-process elaboration over a prepared, read-only Lean environment.
//!
//! Only use trusted snapshots and trusted source. This interface does not sandbox
//! untrusted code. A returned declaration is kernel checked, not a policy verdict.
use crate::elab::{Elab, log::Severity, syntax_cmds::elab_host::ParserView};
use crate::parse::{
    module::Frontend,
    parsers::{Parsers, PlainStore, Src, TopScope},
    state::Export,
    stx::Stx,
};
use std::{
    cell::OnceCell,
    num::NonZeroUsize,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, TryLockError,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

mod catalog;
mod evidence;
mod policy;
pub use catalog::OpenError;

use sha2::{Digest, Sha256};

pub const BUILD: &str = env!("LEAP_BUILD_ID");
pub const LEAN: &str = env!("LEAN_VERSION");
pub const REVISION: &str = env!("LEAN_GITHASH");

#[derive(Clone, Default, Debug)]
pub struct Cancellation(Arc<Control>);

#[derive(Default, Debug)]
struct Control {
    cancelled: AtomicBool,
    phase: AtomicU8,
}

impl Cancellation {
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
    }
    pub fn requested(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }
    /// Current phase, for a single request. A cancellation is final for this token.
    pub fn phase(&self) -> Option<Phase> {
        match self.0.phase.load(Ordering::Acquire) {
            1 => Some(Phase::Load),
            2 => Some(Phase::Parse),
            3 => Some(Phase::Elaborate),
            4 => Some(Phase::Check),
            5 => Some(Phase::Export),
            6 => Some(Phase::Dependencies),
            _ => None,
        }
    }
    fn enter(&self, phase: Phase) {
        self.0.phase.store(phase as u8, Ordering::Release);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub source_bytes: usize,
    pub declarations: usize,
    pub dependencies: usize,
    pub depth: usize,
    pub export_bytes: usize,
    pub duration: Duration,
    pub heartbeats: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            source_bytes: 16 * 1024,
            declarations: 32,
            dependencies: 2048,
            depth: 128,
            export_bytes: 8 * 1024 * 1024,
            duration: Duration::from_secs(12),
            heartbeats: 1_000_000,
        }
    }
}

#[derive(Debug)]
pub struct Request {
    pub id: String,
    pub revision: u64,
    pub module: String,
    pub source: String,
    pub targets: Vec<String>,
    pub limits: Limits,
    pub cancel: Cancellation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    Load = 1,
    Parse,
    Elaborate,
    Check,
    Export,
    Dependencies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Checked,
    SyntaxError,
    TypeError,
    Incomplete,
    Unsupported,
    MissingImport,
    Incompatible,
    Denied,
    Limit,
    Cancelled,
    Internal,
}

#[derive(Debug)]
pub struct Diagnostic {
    pub phase: Phase,
    pub span: Option<Range<usize>>,
    pub message: String,
    pub warning: bool,
}

#[derive(Debug)]
pub struct Report {
    pub id: String,
    pub revision: u64,
    pub module: String,
    pub source_digest: String,
    pub environment_digest: String,
    pub status: Status,
    pub imports: Vec<String>,
    pub import_closure: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub evidence: Option<Evidence>,
    pub timings: Timings,
}

#[derive(Debug, Default)]
pub struct Timings {
    pub load: Duration,
    pub elaborate: Duration,
    pub check: Duration,
    pub export: Duration,
}

#[derive(Debug)]
pub struct Evidence {
    /// Names written by the author, excluding generated matchers and proof terms.
    pub declarations: Vec<String>,
    pub targets: Vec<String>,
    pub assumptions: Vec<String>,
    pub dependencies: Vec<String>,
    pub ndjson: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Environment {
    package: Arc<catalog::Package>,
    root: PathBuf,
    allowed: Vec<String>,
    digest: String,
    bytes: u64,
}

struct Budget {
    package: Arc<catalog::Package>,
    start: Instant,
    limits: Limits,
    cancel: Cancellation,
}

thread_local! {
    static ACTIVE: OnceCell<Budget> = const { OnceCell::new() };
}

pub(crate) fn pinned(path: &Path) -> std::io::Result<Arc<std::fs::File>> {
    ACTIVE.with(|v| {
        v.get()
            .ok_or(std::io::ErrorKind::NotFound)?
            .package
            .file(path)
    })
}

pub(crate) fn bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    ACTIVE.with(|v| {
        v.get()
            .ok_or(std::io::ErrorKind::NotFound)?
            .package
            .read(path)
            .map(<[u8]>::to_vec)
    })
}

pub(crate) fn isolated() -> bool {
    ACTIVE.with(|v| v.get().is_some())
}

pub(crate) fn stopped() -> bool {
    ACTIVE.with(|v| {
        v.get()
            .is_some_and(|b| b.cancel.requested() || b.start.elapsed() >= b.limits.duration)
    })
}

#[derive(Debug)]
struct Failure(Status, String, Option<Range<usize>>);

type Result<T> = std::result::Result<T, Failure>;

fn fail(status: Status, message: impl Into<String>) -> Failure {
    Failure(status, message.into(), None)
}

fn poll() -> Result<()> {
    if crate::stack::exceeded() {
        return Err(fail(Status::Limit, "worker stack limit"));
    }
    ACTIVE.with(|v| {
        if let Some(b) = v.get() {
            if b.cancel.requested() {
                return Err(fail(Status::Cancelled, "request cancelled"));
            }
            if b.start.elapsed() >= b.limits.duration {
                return Err(fail(Status::Limit, "deadline exceeded"));
            }
        }
        Ok(())
    })
}

impl Environment {
    /// A session consumes exactly one revision. No parser state, transient
    /// declarations or borrowed diagnostic data survive the worker thread.
    pub fn session(&self) -> Session {
        Session(self.clone())
    }
}

pub struct Session(Environment);

impl Session {
    pub fn check(self, mut req: Request) -> Report {
        let ceiling = Limits::default();
        req.limits.source_bytes = req.limits.source_bytes.min(ceiling.source_bytes);
        req.limits.declarations = req.limits.declarations.min(ceiling.declarations);
        req.limits.dependencies = req.limits.dependencies.min(ceiling.dependencies);
        req.limits.depth = req.limits.depth.min(ceiling.depth);
        req.limits.export_bytes = req.limits.export_bytes.min(ceiling.export_bytes);
        req.limits.heartbeats = req.limits.heartbeats.min(ceiling.heartbeats);
        req.limits.duration = req.limits.duration.min(ceiling.duration);
        let start = Instant::now();
        let digest = self.0.digest.clone();
        let source_digest = if req.source.len() <= req.limits.source_bytes {
            format!("{:x}", Sha256::digest(req.source.as_bytes()))
        } else {
            String::new()
        };
        let module = req.module.clone();
        let id = req.id.clone();
        let revision = req.revision;
        let cancel = req.cancel.clone();
        let deadline = req.limits.duration;
        // Admit one caller before reserving a stack. Keep the lease on the
        // caller until the checker and its cancellation monitor have joined.
        static WORKER: Mutex<()> = Mutex::new(());
        let _lease = loop {
            if cancel.requested() || start.elapsed() >= deadline {
                let mut report = Report::empty(id, revision);
                report.module = module;
                report.environment_digest = digest;
                report.source_digest = source_digest;
                report.status = if cancel.requested() {
                    Status::Cancelled
                } else {
                    Status::Limit
                };
                report.diagnostics.push(Diagnostic {
                    phase: Phase::Load,
                    span: None,
                    warning: false,
                    message: "request stopped before admission".into(),
                });
                return report;
            }
            match WORKER.try_lock() {
                Ok(lease) => break lease,
                Err(TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
            }
        };
        let worker = std::thread::Builder::new()
            .name("lean-source".into())
            .stack_size(32 << 20)
            .spawn(move || {
                crate::stack::start_session();
                ACTIVE.with(|v| {
                    let _ = v.set(Budget {
                        package: self.0.package.clone(),
                        start,
                        limits: req.limits,
                        cancel: req.cancel.clone(),
                    });
                });
                let mut report = Report::empty(req.id.clone(), req.revision);
                let mut phase = Phase::Load;
                let crlf = if req.source.len() <= req.limits.source_bytes {
                    normalize(&mut req.source)
                } else {
                    Vec::new()
                };
                match self.run(&req, &mut report, &mut phase) {
                    Ok(bundle) => {
                        report.evidence = Some(bundle);
                        report.status = Status::Checked;
                    }
                    Err(Failure(status, message, span)) => {
                        report.status = status;
                        report.diagnostics.push(Diagnostic {
                            phase,
                            span,
                            message: bounded(message),
                            warning: false,
                        });
                    }
                }
                for d in &mut report.diagnostics {
                    if let Some(span) = d.span.as_mut() {
                        span.start += crlf.partition_point(|&i| i < span.start);
                        span.end += crlf.partition_point(|&i| i < span.end);
                    }
                }
                report
            });
        let result = worker.map(std::thread::JoinHandle::join);
        let mut report =
            Report::complete(result, id, revision, &cancel, start.elapsed() >= deadline);
        report.module = module;
        report.environment_digest = digest;
        report.source_digest = source_digest;
        report
    }

    fn run(&self, req: &Request, report: &mut Report, phase: &mut Phase) -> Result<Evidence> {
        let start = Instant::now();
        req.cancel.enter(*phase);
        if req.source.len() > req.limits.source_bytes
            || req.module.len() > 256
            || req.id.len() > 1024
            || req.targets.len() > req.limits.declarations
            || req.targets.iter().any(|n| n.len() > 1024)
            || req.limits.heartbeats == 0
            || req.limits.depth == 0
        {
            return Err(fail(Status::Limit, "request exceeds a configured limit"));
        }
        if !req.module.split('.').all(|s| {
            let mut chars = s.chars();
            chars.next().is_some_and(crate::parse::chars::is_id_first)
                && chars.all(crate::parse::chars::is_id_rest)
        }) {
            return Err(fail(Status::Denied, "invalid module name"));
        }
        leap_kernel::limits::configure(crate::kernel::kernel_rules())
            .map_err(|e| fail(Status::Incompatible, e))?;
        let snap = self.0.root.join("snap");
        let parser = self.0.root.join("parse.jsonl");
        if !self.0.package.unchanged() {
            return Err(fail(Status::Incompatible, "snapshot has changed"));
        }
        let mut m = crate::load_pinned(&snap).map_err(|s| fail(Status::Incompatible, s))?;
        poll()?;
        m.modules =
            crate::modules::Modules::read_with_stop(&snap, &mut m.st.names, &m.env, stopped);
        poll()?;
        let data = self
            .0
            .package
            .read(&parser)
            .map_err(|e| fail(Status::Incompatible, e.to_string()))?;
        let text =
            std::str::from_utf8(data).map_err(|e| fail(Status::Incompatible, e.to_string()))?;
        let export = Export::from_jsonl(text, &mut m.st.names);
        for init in export.builtin()["inits"]
            .as_array()
            .ok_or_else(|| fail(Status::Incompatible, "missing parser metadata"))?
        {
            poll()?;
            let name = crate::parse::state::name_in(&mut m.st.names, init);
            if m.env
                .get(&m.st, name)
                .and_then(|c| c.ready_value())
                .is_none()
            {
                return Err(fail(
                    Status::Incompatible,
                    format!("missing parser initializer {}", m.st.names.display(name)),
                ));
            }
        }
        let mut ps = {
            let mut tables = PlainStore {
                st: &mut m.st,
                env: &m.env,
                ns: &TopScope,
            };
            Parsers::new(&mut Src::new(&mut tables, None), &export)
        };
        let mut e = Elab::new(m);
        poll()?;
        *phase = Phase::Parse;
        req.cancel.enter(*phase);
        let (mut f, header) = Frontend::new(&ps, &mut Src::new(&mut e, None), &req.source);
        poll()?;
        parser_status(&f, &e)?;
        policy::header(&header, &e.m.st.names)?;
        *phase = Phase::Load;
        req.cancel.enter(*phase);
        let name = crate::meta::discr::parse_name(&mut e.m.st.names, &req.module);
        let modules =
            e.m.modules
                .as_mut()
                .ok_or_else(|| fail(Status::Internal, "no module catalog"))?;
        if modules.index(name).is_some() {
            return Err(fail(Status::Denied, "module already in catalog"));
        }
        let mut imports = Vec::new();
        for import in &f.imports {
            let n = crate::meta::discr::parse_name(&mut e.m.st.names, &import.module);
            let idx = modules.index(n).ok_or_else(|| {
                fail(
                    Status::MissingImport,
                    format!("{} missing from Lean {}", import.module, LEAN),
                )
            })?;
            if !self.0.allowed.contains(&import.module) {
                return Err(fail(
                    Status::Denied,
                    format!("import {} not approved", import.module),
                ));
            }
            imports.push((idx, import.exported, import.all, false));
            report.imports.push(import.module.clone());
        }
        let idx = modules.add_module(name, &imports, f.is_module);
        report.import_closure = modules
            .header(idx)
            .modules
            .into_iter()
            .map(|(n, _)| e.m.st.names.display(n))
            .collect();
        poll()?;
        e.m.info.plan_views(modules, std::iter::once(idx));
        poll()?;
        e.m.enter_module(name);
        e.module = name;
        f.start(&mut ps, &mut Src::new(&mut e, None), &export);
        e.new_file(name, f.is_module);
        e.m.opts.max_heartbeats = req.limits.heartbeats.div_ceil(1000);
        e.m.opts.max_rec_depth = 256;
        report.timings.load = start.elapsed();
        let t = Instant::now();
        let mut consts = Vec::new();
        let mut declarations = Vec::new();
        loop {
            *phase = Phase::Parse;
            req.cancel.enter(*phase);
            poll()?;
            let cmd = f.next_command(&mut ps, &mut Src::new(&mut e, None));
            poll()?;
            parser_status(&f, &e)?;
            if Frontend::is_eoi(&ps, &cmd) {
                break;
            }
            let span = range(&cmd);
            let declared = policy::authorize(&cmd, &e.m.st.names)?;
            if consts.len() >= req.limits.declarations {
                return Err(fail(Status::Limit, "declaration limit"));
            }
            *phase = Phase::Elaborate;
            req.cancel.enter(*phase);
            poll()?;
            e.set_parser_view(ParserView {
                scope: f.scope().clone(),
                aliases: ps.alias_info.clone(),
                src: f.file.src.clone(),
            });
            e.begin_command_records();
            let res = e.elab_command(&cmd);
            let effects = e.take_effects();
            if crate::stack::exceeded() || e.m.heartbeats() > req.limits.heartbeats {
                return Err(fail(Status::Limit, "elaboration budget exhausted"));
            }
            poll()?;
            let (messages, errors) = e.take_command_messages();
            for m in messages {
                let loc = byte_pos(&req.source, m.line, m.column).map(|start| {
                    let end = m
                        .end
                        .and_then(|(l, c)| byte_pos(&req.source, l, c))
                        .unwrap_or(start);
                    let located = if end > start {
                        start..end
                    } else {
                        token_at(&cmd, start).unwrap_or(start..start)
                    };
                    policy::operand(&cmd, &e.m.st.names, &located).unwrap_or(located)
                });
                let text = m
                    .text
                    .get()
                    .cloned()
                    .unwrap_or_else(|| "elaboration diagnostic".into());
                if m.flags.has_sorry || m.flags.unsolved_goals {
                    return Err(Failure(Status::Incomplete, text, loc));
                }
                if m.severity == Severity::Error {
                    return Err(Failure(classify(&text), text, loc));
                }
                if m.severity == Severity::Warning && !m.silent && report.diagnostics.len() < 15 {
                    report.diagnostics.push(Diagnostic {
                        phase: *phase,
                        span: loc,
                        message: bounded(text),
                        warning: true,
                    });
                }
            }
            if let Some(s) = errors.into_iter().next() {
                return Err(Failure(classify(&s), s, span));
            }
            if let Err(ex) = res {
                let text = ex.message().map_or_else(
                    || "postponed command".into(),
                    |x| e.error_text(x).to_owned(),
                );
                return Err(Failure(classify(&text), text, span));
            }
            if !effects.commands.is_empty()
                || !effects.parser.is_empty()
                || effects.consts.is_empty()
            {
                return Err(Failure(
                    Status::Unsupported,
                    "command requires other elaboration services".into(),
                    span,
                ));
            }
            if !effects
                .consts
                .iter()
                .any(|item| e.m.st.names.display(item.name) == declared)
            {
                return Err(fail(
                    Status::Incomplete,
                    "declared name missing after elaboration",
                ));
            }
            declarations.push(declared);
            consts.extend(effects.consts);
            if consts.len() > req.limits.declarations {
                return Err(fail(Status::Limit, "declaration limit"));
            }
        }
        report.timings.elaborate = t.elapsed();
        if consts.is_empty() {
            return Err(fail(Status::Incomplete, "no declarations"));
        }
        *phase = Phase::Dependencies;
        req.cancel.enter(*phase);
        let result = evidence::collect(&e, &consts, declarations, req, report, phase)?;
        if !self.0.package.unchanged() {
            return Err(fail(Status::Incompatible, "snapshot changed during check"));
        }
        Ok(result)
    }
}

// Lean parses normalized newlines. Save the offset of each removed CR in
// normalized byte coordinates so diagnostics still refer to the submitted text.
fn normalize(source: &mut String) -> Vec<usize> {
    let positions: Vec<_> = source
        .match_indices("\r\n")
        .enumerate()
        .map(|(removed, (at, _))| at - removed)
        .collect();
    if !positions.is_empty() {
        *source = source.replace("\r\n", "\n");
    }
    positions
}

fn bounded(mut text: String) -> String {
    if text.len() > 4096 {
        let mut end = 4093;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}

fn range(s: &Stx) -> Option<Range<usize>> {
    Some(s.head_info()?.pos()? as usize..s.tail_info()?.end()? as usize)
}

fn byte_pos(source: &str, line: usize, column: usize) -> Option<usize> {
    let mut start = 0;
    for _ in 1..line {
        start += source.get(start..)?.find('\n')? + 1;
    }
    let s = source.get(start..)?.split('\n').next()?;
    Some(
        start
            + s.char_indices()
                .map(|(i, _)| i)
                .chain([s.len()])
                .nth(column)?,
    )
}

fn token_at(tree: &Stx, start: usize) -> Option<Range<usize>> {
    match tree {
        Stx::Node(_, _, children) => children.iter().find_map(|c| token_at(c, start)),
        Stx::Missing => None,
        _ => range(tree).filter(|r| r.start <= start && start < r.end),
    }
}

fn classify(message: &str) -> Status {
    if message.contains("no reflexivity lemma") {
        return Status::Unsupported;
    }
    if message.contains("internal error") {
        return Status::Internal;
    }
    if message.starts_with("unsolved goals") {
        return Status::Incomplete;
    }
    if message.contains("tacticSorry") || message.contains("declaration uses `sorry`") {
        Status::Incomplete
    } else if message.contains("has not been implemented") || message.contains("unsupported") {
        Status::Unsupported
    } else if message.contains("heartbeats") || message.contains("recursion depth") {
        Status::Limit
    } else {
        Status::TypeError
    }
}

fn parser_status(f: &Frontend, e: &Elab<crate::meta::Meta>) -> Result<()> {
    if let Some((start, end, msg)) = f.file.errors.first() {
        let start = f
            .file
            .src
            .floor_char_boundary((*start as usize).min(f.file.src.len()));
        let end = f
            .file
            .src
            .ceil_char_boundary(end.map_or(start, |x| x as usize).min(f.file.src.len()))
            .max(start);
        let prefix = f.file.src[start..end].trim_start();
        let start = if prefix.is_empty() {
            start
        } else {
            end - prefix.len()
        };
        let end = if start == end {
            start + f.file.src[start..].chars().next().map_or(0, char::len_utf8)
        } else {
            end
        };
        return Err(Failure(Status::SyntaxError, msg.clone(), Some(start..end)));
    }
    if let Some((name, _)) = f.file.unsupported.iter().next() {
        return Err(fail(
            Status::Unsupported,
            format!("unsupported parser {}", e.m.st.names.display(*name)),
        ));
    }
    Ok(())
}

impl Report {
    fn complete(
        worker: std::io::Result<std::thread::Result<Self>>,
        id: String,
        revision: u64,
        cancel: &Cancellation,
        expired: bool,
    ) -> Self {
        let mut report = match worker {
            Ok(Ok(report)) => report,
            Ok(Err(_)) => Report::internal(
                id,
                revision,
                cancel.phase().unwrap_or(Phase::Load),
                "elaboration worker failed".into(),
            ),
            Err(e) => Report::internal(id, revision, Phase::Load, e.to_string()),
        };
        cancel.0.phase.store(0, Ordering::Release);
        // A worker failure is never a successful cancellation acknowledgement.
        if report.status != Status::Internal && (cancel.requested() || expired) {
            report.status = if cancel.requested() {
                Status::Cancelled
            } else {
                Status::Limit
            };
            report.evidence = None;
            if report.diagnostics.is_empty() {
                report.diagnostics.push(Diagnostic {
                    phase: Phase::Export,
                    span: None,
                    warning: false,
                    message: "request stopped before completion".to_owned(),
                });
            }
        }
        report
    }

    fn empty(id: String, revision: u64) -> Self {
        Self {
            id,
            revision,
            module: String::new(),
            source_digest: String::new(),
            environment_digest: String::new(),
            status: Status::Internal,
            imports: Vec::new(),
            import_closure: Vec::new(),
            diagnostics: Vec::new(),
            evidence: None,
            timings: Timings::default(),
        }
    }
    fn internal(id: String, revision: u64, phase: Phase, message: String) -> Self {
        let mut r = Self::empty(id, revision);
        r.diagnostics.push(Diagnostic {
            phase,
            span: None,
            message,
            warning: false,
        });
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_worker_cannot_acknowledge_cancellation_or_expiry() {
        for (cancelled, expired) in [(true, false), (false, true), (true, true)] {
            let token = Cancellation::default();
            token.enter(Phase::Parse);
            if cancelled {
                token.cancel();
            }
            let failed: std::thread::Result<Report> = Err(Box::new("failed worker"));
            let report = Report::complete(Ok(failed), "test".into(), 2, &token, expired);
            assert_eq!(report.status, Status::Internal);
            assert_eq!(report.diagnostics[0].phase, Phase::Parse);
            assert!(token.phase().is_none());
            assert!(report.evidence.is_none());
        }
    }
}
