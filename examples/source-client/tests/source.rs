//! Run against a trusted package with LEAP_SOURCE_DIR and LEAP_SOURCE_DIGEST set.
use leap_elab::embedded::{Cancellation, Environment, Limits, Phase, Report, Request, Status};
use std::{env, path::PathBuf, sync::OnceLock, time::Duration};

fn package() -> (PathBuf, String) {
    (
        env::var_os("LEAP_SOURCE_DIR")
            .expect("immutable snapshot directory")
            .into(),
        env::var("LEAP_SOURCE_DIGEST").expect("approved package SHA-256"),
    )
}

fn environment() -> &'static Environment {
    static ENV: OnceLock<Environment> = OnceLock::new();
    ENV.get_or_init(|| {
        let (root, digest) = package();
        Environment::open(
            &root,
            vec![
                "Init".into(),
                "Init.Data.Nat.Basic".into(),
                "Lean.Data.Json.Basic".into(),
            ],
            &digest,
            &Cancellation::default(),
            Duration::from_secs(90),
        )
        .unwrap()
    })
}

fn request(source: &str, revision: u64) -> Request {
    Request {
        id: "scratch".into(),
        module: "Draft".into(),
        source: source.into(),
        revision,
        targets: vec![],
        limits: Limits::default(),
        cancel: Cancellation::default(),
    }
}
fn check(req: Request, expected: Status) -> Report {
    let rev = req.revision;
    let report = environment().session().check(req);
    assert_eq!(report.revision, rev);
    assert_eq!(report.status, expected, "{report:?}");
    assert_eq!(report.environment_digest, environment().digest());
    assert_eq!(report.evidence.is_some(), expected == Status::Checked);
    assert!(report.diagnostics.len() <= 16);
    assert!(report.diagnostics.iter().all(|d| d.message.len() <= 4096));
    report
}

macro_rules! source {
    ($name:literal) => {
        include_str!(concat!("../../../leap/tests/source/", $name, ".lean"))
    };
}

#[test]
fn valid_invalid_corrected_and_independent_session() {
    let mut first = request(source!("Pair"), 1);
    first.targets.push("pairAgain".into());
    let a = check(first, Status::Checked);
    let bad = source!("Wrong");
    let b = check(request(bad, 2), Status::TypeError);
    assert_eq!(&bad[b.diagnostics[0].span.clone().unwrap()], "P");
    assert_ne!(a.source_digest, b.source_digest);
    let c = check(request(source!("Pair"), 3), Status::Checked);
    assert_eq!(a.source_digest, c.source_digest);
    assert_eq!(a.evidence.unwrap().ndjson, c.evidence.unwrap().ndjson);
    check(
        request(&source!("Direct").replace("carry", "pairAgain"), 4),
        Status::Checked,
    );
}

#[test]
fn module_components_are_lean_identifiers() {
    for module in ["", ".", "Root.", "Bad.0", "18446744073709551616", "Data.9x"] {
        let mut r = request(source!("Direct"), 1);
        r.module = module.into();
        check(r, Status::Denied);
    }
    let mut valid = request(source!("Direct"), 2);
    valid.module = "Draft.α₂".into();
    check(valid, Status::Checked);
}

#[test]
fn offsets_refer_to_original_bytes() {
    for nl in ["\n", "\r\n"] {
        let src = source!("Wrong")
            .replace("pairAgain", "πρώτο")
            .replace('\n', nl);
        let report = check(request(&src, 1), Status::TypeError);
        let at = src.rfind('P').unwrap();
        assert_eq!(report.diagnostics[0].span, Some(at..at + 1));
        let src = source!("Syntax").replace('\n', nl);
        let report = check(request(&src, 2), Status::SyntaxError);
        assert_eq!(&src[report.diagnostics[0].span.clone().unwrap()], ")");
    }
    let src = "theorem tab (α : Prop) (a : α) : α := by\r\n\texact a\r\n";
    let report = check(request(src, 3), Status::SyntaxError);
    assert_eq!(&src[report.diagnostics[0].span.clone().unwrap()], "\t");
}

#[test]
fn unsupported_or_partial_input_never_produces_evidence() {
    use Status::*;
    for (src, status) in [
        (source!("Missing"), MissingImport),
        (source!("NoTactic"), Unsupported),
        (source!("Partial"), TypeError),
        (source!("Unauthorized"), Denied),
        (source!("Gap"), Incomplete),
        (source!("Incomplete"), Incomplete),
        (source!("Indirect"), Incomplete),
        (
            "theorem sorryUse (P : Prop) : P := sorryAx P false\n",
            Incomplete,
        ),
        ("import Lean\n", Denied),
        ("unsafe def item : Nat := 1\n", Denied),
        ("@[simp] theorem foo : True := True.intro\n", Denied),
        ("set_option maxHeartbeats 0\n", Denied),
        ("", Incomplete),
    ] {
        check(request(src, 1), status);
    }
    let mut req = request(source!("Direct"), 2);
    req.targets.push("notDeclared".into());
    check(req, Incomplete);
    check(request(source!("Direct"), 3), Checked);
}

#[test]
fn evidence_contains_targets_imports_and_assumptions() {
    let report = check(request(source!("Imported"), 1), Status::Checked);
    assert!(report.imports.iter().any(|n| n == "Init.Data.Nat.Basic"));
    let ev = report.evidence.unwrap();
    assert!(ev.dependencies.iter().any(|n| n == "Nat.add_zero"));
    assert!(!ev.ndjson.is_empty());
    assert!(ev.assumptions.is_empty());
    let ev = check(request(source!("Additional"), 2), Status::Checked)
        .evidence
        .unwrap();
    assert_eq!(ev.assumptions, ["givenStatement"]);
    let mut req = request(source!("Reference"), 3);
    req.targets = vec!["usePrevious".into()];
    let ev = check(req, Status::Checked).evidence.unwrap();
    assert_eq!(ev.declarations, ["carry", "usePrevious"]);
    assert!(ev.dependencies.contains(&"carry".to_owned()));
    for s in [
        source!("Proof"),
        source!("Closed"),
        source!("CompareFive"),
        source!("CompareSix"),
        source!("Granted"),
        source!("Changed"),
        source!("Definition"),
    ] {
        check(request(s, 4), Status::Checked);
    }
}

#[test]
fn a_heartbeat_refusal_is_repeatable_across_successful_revisions() {
    for revision in [1, 3] {
        let mut limited = request(source!("Pair"), revision);
        limited.limits.heartbeats = 1;
        let result = check(limited, Status::Limit);
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].phase, Phase::Elaborate);
        assert_eq!(
            result.diagnostics[0].message,
            "elaboration budget exhausted"
        );
        check(request(source!("Pair"), revision + 1), Status::Checked);
    }
}

#[test]
fn budgets_and_cancelled_load_allow_retry() {
    let token = Cancellation::default();
    token.cancel();
    let mut req = request(source!("Pair"), 1);
    req.cancel = token;
    check(req, Status::Cancelled);
    for change in [
        Limits {
            duration: Duration::ZERO,
            ..Default::default()
        },
        Limits {
            heartbeats: 1,
            ..Default::default()
        },
        Limits {
            dependencies: 1,
            ..Default::default()
        },
        Limits {
            declarations: 0,
            ..Default::default()
        },
        Limits {
            depth: 0,
            ..Default::default()
        },
        Limits {
            source_bytes: 2,
            ..Default::default()
        },
        Limits {
            export_bytes: 1,
            ..Default::default()
        },
    ] {
        let mut req = request(source!("Pair"), 2);
        req.limits = change;
        check(req, Status::Limit);
    }
    let req = request(source!("Pair"), 3);
    let cancel = req.cancel.clone();
    let env = environment();
    let bg = std::thread::spawn(move || env.session().check(req));
    while !bg.is_finished() && cancel.phase() != Some(Phase::Load) {
        std::thread::yield_now();
    }
    cancel.cancel();
    let result = bg.join().unwrap();
    assert_eq!(result.status, Status::Cancelled);
    assert!(result.evidence.is_none());
    assert!(cancel.phase().is_none());
    check(request(source!("Pair"), 4), Status::Checked);
}

#[test]
fn cancelling_a_parse_preserves_parser_invariants_and_allows_retry() {
    let env = environment();
    let text = (0..24)
        .map(|i| format!("theorem t{i} (P : Prop) (h : P) : P ∧ P := by\n  constructor\n  · exact h\n  · exact h\n"))
        .collect::<String>();
    let mut parsed = 0;
    let mut cancelled = 0;
    for revision in 1..=24 {
        let req = request(&text, revision);
        let token = req.cancel.clone();
        let bg = std::thread::spawn(move || env.session().check(req));
        // Pass the import header before interrupting a declaration parser.
        for phase in [Phase::Elaborate, Phase::Parse] {
            while !bg.is_finished() && token.phase() != Some(phase) {
                std::thread::yield_now();
            }
        }
        if !revision.is_multiple_of(4) {
            std::thread::sleep(Duration::from_micros(revision * 5));
        }
        let phase = token.phase();
        token.cancel();
        let result = bg.join().unwrap();
        if result.status == Status::Checked {
            // Completion can win the race while the scheduler parks this thread.
            assert!(result.evidence.is_some() && token.phase().is_none());
            continue;
        }
        assert_eq!(result.status, Status::Cancelled, "{result:?}");
        assert!(result.evidence.is_none() && token.phase().is_none());
        assert_eq!(result.diagnostics.len(), 1);
        if result.diagnostics[0].message == "request stopped before completion" {
            // A token requested during teardown did not interrupt the parser.
            assert_eq!(result.diagnostics[0].phase, Phase::Export);
            continue;
        }
        assert_eq!(result.diagnostics[0].message, "request cancelled");
        cancelled += 1;
        if phase == Some(Phase::Parse) && result.diagnostics[0].phase == Phase::Parse {
            parsed += 1;
        }
        if cancelled >= 12 && parsed > 0 {
            break;
        }
    }
    assert!(cancelled >= 12 && parsed > 0);
    check(request(&text, 25), Status::Checked);
}

#[test]
fn excessive_parser_nesting_stops_and_the_next_revision_succeeds() {
    let text = format!(
        "theorem deep (P : Prop) (p : P) : P := {}p{}\n",
        "(".repeat(4000),
        ")".repeat(4000),
    );
    let result = check(request(&text, 1), Status::Limit);
    assert!(matches!(
        result.diagnostics[0].phase,
        Phase::Parse | Phase::Elaborate
    ));
    check(request(source!("Direct"), 2), Status::Checked);
}

#[test]
fn opening_requires_exact_data_and_a_live_token() {
    let (root, digest) = package();
    let token = Cancellation::default();
    token.cancel();
    let error =
        Environment::open(&root, vec![], &digest, &token, Duration::from_secs(60)).unwrap_err();
    assert_eq!(error.0, Status::Cancelled);
    let error = Environment::open(
        &root,
        vec![],
        &"0".repeat(64),
        &Cancellation::default(),
        Duration::from_secs(60),
    )
    .unwrap_err();
    assert_eq!(error.0, Status::Incompatible);
    assert_ne!(environment().bytes(), 0);
}

#[test]
fn targets_respect_structural_names_and_actual_dependencies() {
    let mut r = request(source!("Unused"), 1);
    r.targets = vec!["regular".into()];
    let ev = check(r, Status::Checked).evidence.unwrap();
    assert_eq!(ev.targets, ["regular"]);
    assert!(ev.assumptions.is_empty());
    assert!(!ev.dependencies.iter().any(|s| s == "unusedAssumption"));
    assert!(
        !String::from_utf8(ev.ndjson)
            .unwrap()
            .contains("unusedAssumption")
    );
    let mut duplicate = request(source!("Direct"), 2);
    duplicate.targets = vec!["carry".into(), "carry".into()];
    check(duplicate, Status::Incomplete);
    let mut shallow = request(source!("Separate"), 3);
    shallow.limits.depth = 1;
    check(shallow, Status::Limit);
    check(request(source!("Separate"), 4), Status::Checked);
    let mut quoted = request(source!("Quoted"), 5);
    quoted.targets = vec!["Nat.add_zero".into()];
    check(quoted, Status::Unsupported);
    check(
        request("import «Init.Data.Nat.Basic»\n", 6),
        Status::Unsupported,
    );
    check(request(source!("AxiomGap"), 7), Status::Incomplete);
    check(request(source!("OpenGoals"), 8), Status::Incomplete);
}

#[test]
fn the_same_name_can_prove_different_bounds() {
    let exact = check(request(source!("Boundary"), 1), Status::Checked);
    let weaker = check(request(source!("Weaker"), 2), Status::Checked);
    let exact = exact.evidence.unwrap();
    let weaker = weaker.evidence.unwrap();
    assert_eq!(exact.targets, ["boundary"]);
    assert_eq!(exact.targets, weaker.targets);
    assert_eq!(exact.assumptions, ["propext"]);
    assert_eq!(weaker.assumptions, ["propext"]);
    assert_ne!(exact.ndjson, weaker.ndjson);
    assert!(exact.dependencies.iter().any(|name| name == "Int.le_trans"));
}

#[test]
fn a_nondefault_module_is_required_and_included() {
    let from_default = check(request(source!("Omitted"), 1), Status::TypeError);
    let explicit = check(request(source!("ExtraImport"), 2), Status::Checked);
    let has_json = |r: &Report| r.import_closure.iter().any(|s| s == "Lean.Data.Json.Basic");
    assert!(!has_json(&from_default));
    assert!(has_json(&explicit));
    assert!(explicit.import_closure.len() > explicit.imports.len());
}

#[test]
fn rename_cannot_swap_out_the_approved_snapshot() {
    use std::fs;
    let (root, digest) = package();
    let tmp = env::temp_dir().join(format!("source-pinned-{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();
    fs::create_dir(tmp.join("snap")).unwrap();
    // The installed package may be read-only or on a different volume.
    let stage = |from: PathBuf, to: PathBuf| {
        fs::hard_link(&from, &to)
            .or_else(|_| fs::copy(from, to).map(drop))
            .unwrap();
    };
    for f in fs::read_dir(root.join("snap")).unwrap() {
        let f = f.unwrap();
        stage(f.path(), tmp.join("snap").join(f.file_name()));
    }
    stage(root.join("parse.jsonl"), tmp.join("parse.jsonl"));
    let e = Environment::open(
        &tmp,
        vec!["Init".into()],
        &digest,
        &Cancellation::default(),
        Duration::from_secs(60),
    )
    .unwrap();
    // Replace a name while the original data stays pinned by the environment.
    fs::remove_file(tmp.join("snap/env.bin")).unwrap();
    fs::write(tmp.join("snap/env.bin"), b"replacement").unwrap();
    fs::remove_file(tmp.join("parse.jsonl")).unwrap();
    let r = e.session().check(request(source!("Direct"), 1));
    fs::remove_dir_all(tmp).unwrap();
    assert_eq!(r.status, Status::Checked);
    assert_eq!(r.environment_digest, digest);
    check(request(source!("Direct"), 2), Status::Checked);
}

#[test]
fn pure_init_terms_and_tactics_produce_closed_evidence() {
    let sources = include_str!("terms/expressions.lean");
    for (i, body) in sources.split("\n\ntheorem ").skip(1).enumerate() {
        let name = body.split_whitespace().next().unwrap();
        let text = format!("import Init\ntheorem {body}\n");
        let mut req = request(&text, i as u64);
        req.targets.push(name.to_owned());
        let report = check(req, Status::Checked);
        let ev = report.evidence.unwrap();
        assert_eq!(ev.declarations, [name]);
        assert!(
            ev.assumptions
                .iter()
                .all(|v| matches!(v.as_str(), "propext" | "Classical.choice" | "Quot.sound"))
        );
        assert!(!ev.ndjson.is_empty());
        assert!(ev.dependencies.iter().any(|d| d == name));
    }
    assert_eq!(sources.matches("\n\ntheorem ").count(), 60);
}

#[test]
fn native_tactics_respect_limits_and_cannot_hide_missing_proofs() {
    let input = "import Init\ntheorem bound (x : Nat) : x ≤ x + 1 := by omega";
    let mut req = request(input, 1);
    req.limits.export_bytes = 2048;
    check(req, Status::Limit);
    let mut req = request(input, 2);
    req.limits.dependencies = 16;
    check(req, Status::Limit);
    let req = request(input, 3);
    req.cancel.cancel();
    check(req, Status::Cancelled);
    for text in [
        "theorem a (n : Nat) : n = n := by have h : n = n := by sorry; exact h",
        "theorem a (P : Prop) : P := by admit",
        "theorem a (n : Nat) : n = n+1 := by simp",
        "theorem a (n : Nat) : n > n+1 := by omega",
        "theorem a (n : Nat) : n = n := by native_decide",
        "theorem a : True := by run_tac skip",
        "theorem a : True := by exact (by run_tac skip)",
        "partial def recursor (n : Nat) : Nat := recursor n",
        "syntax \"x\" : command",
        "macro \"ok\" : term => ``(True)",
        "#eval 2 + 3",
        "#print Nat",
        "#check Nat",
        "import Mathlib\ntheorem a : True := by trivial",
    ] {
        let report = environment().session().check(request(text, 4));
        assert!(
            !matches!(report.status, Status::Checked | Status::Internal),
            "{text}"
        );
        assert!(report.evidence.is_none());
    }
    check(request(input, 5), Status::Checked);
}

#[test]
fn author_declarations_and_internal_helpers_stay_distinct() {
    let text = "theorem bound (x : Nat) : x≤x+1 := by omega";
    let ev = check(request(text, 1), Status::Checked).evidence.unwrap();
    assert_eq!(ev.declarations, ["bound"]);
    assert_eq!(ev.targets, ["bound"]);
    let helper = ev
        .dependencies
        .iter()
        .find(|v| v.starts_with("bound."))
        .unwrap();
    let mut req = request(text, 2);
    req.targets = vec![helper.clone()];
    check(req, Status::Incomplete);
    let extra = format!("theorem userHelper : True := by trivial\n{text}");
    let mut req = request(&extra, 3);
    req.targets = vec!["bound".into()];
    let ev = check(req, Status::Checked).evidence.unwrap();
    assert_eq!(ev.declarations, ["userHelper", "bound"]);
    assert_eq!(ev.targets, ["bound"]);
}
