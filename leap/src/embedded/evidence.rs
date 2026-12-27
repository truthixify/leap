//! Build the dependency closure once for typed checking and export.
use super::*;
use crate::build::export::{export_checked, used_constants};
use crate::env::{Const, Env, Kind, LazyExpr, Store};
use crate::name::Name;
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::{self, Write};

struct Closure<'a> {
    st: &'a Store,
    env: &'a Env,
    local: FxHashMap<Name, &'a Const>,
    seen: FxHashSet<Name>,
    heights: FxHashMap<Name, usize>,
    work: usize,
    order: Vec<Const>,
    limits: Limits,
    assumptions: Vec<String>,
}

impl Closure<'_> {
    fn find(&self, n: Name) -> Result<Const> {
        let mut c = self
            .local
            .get(&n)
            .copied()
            .or_else(|| self.env.get(self.st, n))
            .ok_or_else(|| {
                fail(
                    Status::Incomplete,
                    format!("missing constant {}", self.st.names.display(n)),
                )
            })?
            .clone();
        if c.unsafe_ || matches!(c.kind, Kind::Def { partial: true, .. }) {
            return Err(fail(
                Status::Denied,
                format!("unsafe or partial constant {}", self.st.names.display(n)),
            ));
        }
        if let Kind::Thm { ref mut value, .. } = c.kind {
            *value = LazyExpr::ready(self.env.thm_value(self.st, value).ok_or_else(|| {
                fail(
                    Status::Incomplete,
                    format!("unavailable proof {}", self.st.names.display(n)),
                )
            })?);
        }
        Ok(c)
    }

    fn visit(&mut self, n: Name, depth: usize) -> Result<usize> {
        poll()?;
        if let Some(&height) = self.heights.get(&n) {
            if depth + height > self.limits.depth {
                return Err(fail(Status::Limit, "dependency depth"));
            }
            return Ok(height);
        }
        // Recursive references within an inductive block share a depth.
        if self.seen.contains(&n) {
            return Ok(0);
        }
        if depth > self.limits.depth || self.seen.len() >= self.limits.dependencies {
            return Err(fail(Status::Limit, "dependency limit"));
        }
        let c = self.find(n)?;
        let group = match &c.kind {
            Kind::Ctor { induct, .. } => return self.visit(*induct, depth),
            Kind::Induct { all, .. } | Kind::Rec { all, .. } => {
                let mut block = Vec::new();
                for (index, &name) in all.iter().enumerate() {
                    let ty = self.find(name)?;
                    let Kind::Induct { ctors, nnested, .. } = &ty.kind else {
                        return Err(fail(Status::Unsupported, "missing inductive declaration"));
                    };
                    block.push(ty.clone());
                    for ctor in ctors {
                        block.push(self.find(*ctor)?);
                    }
                    let rec = self.st.names.str_shared(name, "rec");
                    block.push(self.find(rec)?);
                    // The kernel creates auxiliary recursors for nested
                    // occurrences at the first type of a mutual block.
                    if index == 0 {
                        if *nnested as usize > self.limits.dependencies.saturating_sub(block.len())
                        {
                            return Err(fail(Status::Limit, "dependency limit"));
                        }
                        for i in 1..=*nnested {
                            poll()?;
                            let rec = self.st.names.str_shared(name, &format!("rec_{i}"));
                            let aux = self.find(rec)?;
                            if !matches!(&aux.kind, Kind::Rec { all: group, .. } if group == all) {
                                return Err(fail(
                                    Status::Unsupported,
                                    "inconsistent nested recursor",
                                ));
                            }
                            block.push(aux);
                        }
                    }
                }
                if !block.iter().any(|m| m.name == n) {
                    return Err(fail(Status::Unsupported, "nonstandard recursor"));
                }
                block
            }
            Kind::Quot(_) => {
                // Quotient declarations are installed as one package after Eq.
                self.visit(self.st.names.str_shared(Name::ANON, "Eq"), depth + 1)?;
                let q = self.st.names.str_shared(Name::ANON, "Quot");
                let mut block = vec![self.find(q)?];
                for suffix in ["mk", "lift", "ind"] {
                    block.push(self.find(self.st.names.str_shared(q, suffix))?);
                }
                if !block.iter().any(|item| item.name == n)
                    || !block
                        .iter()
                        .enumerate()
                        .all(|(i, c)| matches!(c.kind, Kind::Quot(k) if usize::from(k) == i))
                {
                    return Err(fail(Status::Unsupported, "inconsistent quotient block"));
                }
                block
            }
            Kind::Axiom => {
                let name = self.st.names.display(n);
                if name == "sorryAx" {
                    return Err(fail(Status::Incomplete, "proof contains sorry"));
                }
                self.assumptions.push(name);
                vec![c]
            }
            _ => vec![c],
        };
        if self.seen.len().saturating_add(group.len()) > self.limits.dependencies {
            return Err(fail(Status::Limit, "dependency limit"));
        }
        self.seen.extend(group.iter().map(|item| item.name));
        let mut height = 0;
        for item in &group {
            for expr in std::iter::once(item.ty).chain(item.ready_value()) {
                let deps = used_constants(self.st, expr, &mut self.work, true)
                    .ok_or_else(|| fail(Status::Limit, "expanded term limit"))?;
                for dep in deps {
                    if !group.iter().any(|c| c.name == dep) {
                        height = height.max(1 + self.visit(dep, depth + 1)?);
                    }
                }
            }
        }
        for item in &group {
            self.heights.insert(item.name, height);
        }
        self.order.extend(group);
        Ok(height)
    }
}

struct Buffer {
    bytes: Vec<u8>,
    limit: usize,
}
impl Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if stopped() || buf.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other("evidence limit"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn collect(
    e: &Elab<crate::meta::Meta>,
    cs: &[Const],
    declarations: Vec<String>,
    req: &Request,
    report: &mut Report,
    phase: &mut Phase,
) -> Result<Evidence> {
    let t = Instant::now();
    let mut closure = Closure {
        st: &e.m.st,
        env: &e.m.env,
        local: cs.iter().map(|c| (c.name, c)).collect(),
        seen: FxHashSet::default(),
        heights: FxHashMap::default(),
        work: 256 * 1024,
        order: Vec::new(),
        limits: req.limits,
        assumptions: Vec::new(),
    };
    let names = cs
        .iter()
        .map(|c| policy::plain_name(&e.m.st.names, c.name))
        .collect::<Result<Vec<_>>>()?;
    let targets = if req.targets.is_empty() {
        &declarations
    } else {
        &req.targets
    };
    let selected: FxHashSet<_> = targets.iter().collect();
    if closure.local.len() != cs.len()
        || selected.len() != targets.len()
        || targets.iter().any(|n| !declarations.contains(n) || !names.contains(n))
    {
        return Err(fail(Status::Incomplete, "missing or duplicate declaration"));
    }
    for (c, name) in cs.iter().zip(&names) {
        if selected.contains(name) {
            closure.visit(c.name, 0)?;
        }
    }
    let selected_len = closure.order.len();
    let assumptions = std::mem::take(&mut closure.assumptions);
    // Settle the entire revision. An unrelated local axiom is not an
    // assumption of a selected theorem unless its proof actually uses it.
    for c in cs {
        closure.visit(c.name, 0)?;
    }
    poll()?;
    let consts: Vec<_> = closure.order.iter().collect();
    *phase = Phase::Check;
    let mut k = crate::kernel::Kernel::empty(NonZeroUsize::MIN);
    checked(req, || {
        use crate::kernel::report::Exception;
        k.check_finished(&e.m.st, &consts).map_err(|s| {
            let status = match k.take_report().map(|r| r.exception) {
                Some(
                    Exception::DeterministicTimeout
                    | Exception::ExcessiveMemory
                    | Exception::DeepRecursion,
                ) => Status::Limit,
                Some(Exception::Interrupted) if req.cancel.requested() => Status::Cancelled,
                Some(Exception::Interrupted) => Status::Limit,
                _ if s.contains("internal error") => Status::Internal,
                _ if s.contains("deterministic timeout") => Status::Limit,
                _ => classify(&s),
            };
            fail(status, s)
        })
    })?;
    poll()?;
    report.timings.check = t.elapsed();
    *phase = Phase::Export;
    req.cancel.enter(*phase);
    let t = Instant::now();
    let consts = &consts[..selected_len];
    let dependencies = consts
        .iter()
        .map(|c| e.m.st.names.display(c.name))
        .collect();
    let mut out = Buffer {
        bytes: Vec::new(),
        limit: req.limits.export_bytes,
    };
    let result = export_checked(&e.m.st, &e.m.env, consts, targets, &mut out);
    poll()?;
    result.map_err(|s| {
        fail(
            if s.contains("evidence limit") {
                Status::Limit
            } else {
                Status::Unsupported
            },
            s,
        )
    })?;
    report.timings.export = t.elapsed();
    Ok(Evidence {
        targets: targets.clone(),
        declarations,
        assumptions,
        dependencies,
        ndjson: out.bytes,
    })
}

// The upstream kernel takes a static cancellation flag. A session holds
// the exclusive worker lease through flush and the watchdog's shutdown.
fn checked(req: &Request, check: impl FnOnce() -> Result<()>) -> Result<()> {
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    static STOP: AtomicBool = AtomicBool::new(false);
    poll()?;
    let deadline = ACTIVE
        .with(|b| b.get().map(|b| b.start + b.limits.duration))
        .ok_or_else(|| fail(Status::Internal, "missing session deadline"))?;
    STOP.store(false, Ordering::Release);
    let result = std::thread::scope(|scope| {
        let (done, rx) = sync_channel::<()>(1);
        let monitor = std::thread::Builder::new()
            .name("lean-deadline".into())
            .spawn_scoped(scope, move || {
                loop {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if req.cancel.requested() || remaining.is_zero() {
                        STOP.store(true, Ordering::Release);
                        break;
                    }
                    if !matches!(
                        rx.recv_timeout(remaining.min(Duration::from_millis(2))),
                        Err(RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            })
            .map_err(|e| fail(Status::Internal, e.to_string()))?;
        req.cancel.enter(Phase::Check);
        let result = leap_kernel::limits::with_limits(req.limits.heartbeats, 512, &STOP, check);
        drop(done);
        monitor
            .join()
            .map_err(|_| fail(Status::Internal, "deadline worker failed"))?;
        Ok(result)
    })?;
    poll()?;
    result
}
