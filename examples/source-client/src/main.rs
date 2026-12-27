use leap_elab::embedded::{Environment, Request, Status};
use std::{env, fs, path::Path, process::ExitCode};

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let root = args
        .next()
        .ok_or("expected a snapshot directory followed by Lean source files")?;
    let digest = args.next().ok_or("expected the approved snapshot digest")?;
    if args.len() == 0 {
        return Err("expected at least one source file".into());
    }
    let output = env::var_os("EVIDENCE_DIR");
    if let Some(dir) = &output {
        // Require a new directory so a failed revision cannot inherit a previous proof.
        fs::create_dir(dir)?;
    }
    let env = Environment::open(
        Path::new(&root),
        vec![
            "Init".into(),
            "Init.Data.Nat.Basic".into(),
            "Lean.Data.Json.Basic".into(),
        ],
        &digest,
        &Default::default(),
        std::time::Duration::from_secs(60),
    )?;
    let mut accepted = true;
    for (revision, file) in args.enumerate() {
        let source = fs::read_to_string(&file)?;
        let report = env.session().check(Request {
            id: file,
            module: "Sample".into(),
            revision: revision as u64,
            source,
            targets: vec![],
            limits: Default::default(),
            cancel: Default::default(),
        });
        println!(
            "{} {} {:?} {:?} {:?}",
            report.id, report.revision, report.status, report.imports, report.timings
        );
        for d in report.diagnostics {
            println!("{:?} {:?} {}", d.phase, d.span, d.message);
        }
        if let Some(ev) = report.evidence {
            println!(
                "{:?} assumptions={:?} dependencies={} bytes={}",
                ev.declarations,
                ev.assumptions,
                ev.dependencies.len(),
                ev.ndjson.len()
            );
            if let Some(out) = output.as_ref() {
                fs::write(Path::new(out).join(format!("{revision}.jsonl")), ev.ndjson)?;
            }
        }
        accepted &= report.status == Status::Checked;
    }
    Ok(if accepted {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
