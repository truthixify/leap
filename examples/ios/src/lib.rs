//! A single-editor bridge. The CLI example calls the same Rust API without FFI.
use leap_elab::embedded::{Cancellation, Environment, Limits, OpenError, Request, Status};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    ffi::{CString, c_char},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Input {
    directory: PathBuf,
    digest: String,
    source: String,
}

struct Package {
    directory: PathBuf,
    digest: String,
    environment: Environment,
}

static PACKAGE: OnceLock<Package> = OnceLock::new();

fn check(input: Input, revision: u64, cancel: Cancellation) -> Result<Value, OpenError> {
    let cold = PACKAGE.get().is_none();
    let start = Instant::now();
    if cold {
        let environment = Environment::open(
            &input.directory,
            vec!["Init".into()],
            &input.digest,
            &cancel,
            Duration::from_secs(90),
        )?;
        let _ = PACKAGE.set(Package {
            directory: input.directory.clone(),
            digest: input.digest.clone(),
            environment,
        });
    }
    let package = PACKAGE.get().expect("package opened");
    if input.directory != package.directory || input.digest != package.digest {
        return Err(OpenError(
            Status::Incompatible,
            "Environment changed. Relaunch to reopen it.".into(),
        ));
    }
    let open_us = start.elapsed().as_micros();
    let started = Instant::now();
    let report = package.environment.session().check(Request {
        id: format!("editor-{revision}"),
        module: "Example".into(),
        source: input.source,
        revision,
        targets: vec![],
        limits: Limits::default(),
        cancel,
    });
    let check_us = started.elapsed().as_micros();
    let diagnostics: Vec<_> = report
        .diagnostics
        .iter()
        .map(|d| {
            json!({
                "phase": format!("{:?}", d.phase),
                "text": d.message,
                "warning": d.warning,
                "start": d.span.as_ref().map(|s| s.start),
                "end": d.span.as_ref().map(|s| s.end),
            })
        })
        .collect();
    let evidence = match (report.status, report.evidence) {
        (Status::Checked, Some(e)) if !e.targets.is_empty() && !e.ndjson.is_empty() => json!({
            "targets": e.targets,
            "assumptions": e.assumptions,
            "dependencies": e.dependencies.len(),
            "bytes": e.ndjson.len(),
        }),
        (Status::Checked, _) | (_, Some(_)) => {
            return Err(OpenError(Status::Internal, "Inconsistent evidence.".into()));
        }
        _ => Value::Null,
    };
    Ok(json!({
        "revision": report.revision,
        "status": format!("{:?}", report.status),
        "diagnostics": diagnostics,
        "evidence": evidence,
        "timing": {
            "open": cold.then_some(open_us),
            "check": check_us,
            "load": report.timings.load.as_micros(),
            "elaborate": report.timings.elaborate.as_micros(),
            "dependenciesAndKernel": report.timings.check.as_micros(),
            "export": report.timings.export.as_micros(),
        },
        "imports": report.imports,
    }))
}

struct Active {
    revision: u64,
    started: bool,
    token: Cancellation,
}
static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "C" fn leap_example_begin() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Ok(mut slot) = ACTIVE.lock() else {
        return 0;
    };
    if slot.is_some() {
        return 0;
    }
    let revision = NEXT.fetch_add(1, Ordering::Relaxed);
    *slot = Some(Active {
        revision,
        started: false,
        token: Cancellation::default(),
    });
    revision
}

#[unsafe(no_mangle)]
pub extern "C" fn leap_example_cancel(revision: u64) {
    if let Ok(slot) = ACTIVE.lock()
        && let Some(a) = slot.as_ref()
        && a.revision == revision
    {
        a.token.cancel();
    }
}

fn run(revision: u64, bytes: &[u8]) -> Result<Value, OpenError> {
    let token = {
        let mut slot = ACTIVE
            .lock()
            .map_err(|_| OpenError(Status::Internal, "Editor unavailable.".into()))?;
        let active = slot
            .as_mut()
            .filter(|a| !a.started && a.revision == revision)
            .ok_or_else(|| OpenError(Status::Denied, "Unknown revision.".into()))?;
        active.started = true;
        active.token.clone()
    };
    let result = std::panic::catch_unwind(|| {
        if token.requested() {
            return Err(OpenError(Status::Cancelled, "Check cancelled.".into()));
        }
        if bytes.len() > 128 * 1024 {
            return Err(OpenError(Status::Limit, "Editor input too long.".into()));
        }
        let input =
            serde_json::from_slice(bytes).map_err(|e| OpenError(Status::Denied, e.to_string()))?;
        check(input, revision, token.clone())
    })
    .unwrap_or_else(|_| Err(OpenError(Status::Internal, "Check failed.".into())));
    *ACTIVE
        .lock()
        .map_err(|_| OpenError(Status::Internal, "Editor unavailable.".into()))? = None;
    finish(result, token.requested())
}

fn finish(result: Result<Value, OpenError>, cancelled: bool) -> Result<Value, OpenError> {
    let internal = match &result {
        Ok(report) => report["status"] == "Internal",
        Err(error) => error.0 == Status::Internal,
    };
    if cancelled && !internal {
        return Err(OpenError(Status::Cancelled, "Check cancelled.".into()));
    }
    result
}

/// # Safety
/// A non-null input must point to count readable bytes in one allocation
/// (at most isize::MAX bytes), kept immutable until this call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leap_example_check(
    revision: u64,
    input: *const u8,
    count: usize,
) -> *mut c_char {
    let bytes = if input.is_null() {
        &[]
    } else {
        // SAFETY: guaranteed by the caller for the duration of the call.
        unsafe { std::slice::from_raw_parts(input, count) }
    };
    let response = run(revision, bytes).unwrap_or_else(|OpenError(status, message)| {
        json!({
            "revision": revision,
            "status": format!("{status:?}"),
            "message": message,
            "diagnostics": [],
        })
    });
    CString::new(response.to_string())
        .expect("JSON escapes NUL")
        .into_raw()
}

/// # Safety
/// Pass null or an unmodified pointer returned by leap_example_check exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn leap_example_free(reply: *mut c_char) {
    if !reply.is_null() {
        // SAFETY: ownership of this CString passes back from the caller.
        unsafe { drop(CString::from_raw(reply)) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_cancellation_discards_results_but_preserves_internal_failures() {
        let error = OpenError(Status::Internal, "worker failed".into());
        assert_eq!(finish(Err(error), true).unwrap_err().0, Status::Internal);
        let report = json!({"status":"Internal"});
        assert_eq!(finish(Ok(report.clone()), true).unwrap(), report);
        let checked = json!({"status":"Checked"});
        assert_eq!(finish(Ok(checked), true).unwrap_err().0, Status::Cancelled);
    }
}
