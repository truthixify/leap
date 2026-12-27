use leap_ios_example::{
    leap_example_begin, leap_example_cancel, leap_example_check, leap_example_free,
};
use serde_json::{Value, json};
use std::{env, ffi::CStr};

fn call(id: u64, input: &[u8]) -> Value {
    // SAFETY: the input slice lives through the call. Copy the JSON before freeing it.
    unsafe {
        let output = leap_example_check(id, input.as_ptr(), input.len());
        let response = CStr::from_ptr(output).to_bytes().to_vec();
        leap_example_free(output);
        let reply: Value = serde_json::from_slice(&response).unwrap();
        assert_eq!(reply["revision"], id);
        reply
    }
}

#[test]
fn editor_session() {
    let id = leap_example_begin();
    assert_ne!(id, 0);
    assert_eq!(leap_example_begin(), 0);
    assert_eq!(call(id + 1, b"{}")["status"], "Denied");
    leap_example_cancel(id);
    assert_eq!(call(id, b"{}")["status"], "Cancelled");
    assert_eq!(call(leap_example_begin(), b"bad json")["status"], "Denied");

    let digest = env::var("LEAP_SOURCE_DIGEST").expect("approved package digest");
    let check = |source: &str, hash: &str| {
        let input = json!({
            "directory": env::var("LEAP_SOURCE_DIR").expect("prepared package"),
            "digest": hash, "source": source
        });
        let revision = leap_example_begin();
        assert!(revision > id);
        leap_example_cancel(id);
        call(revision, input.to_string().as_bytes())
    };
    let swap = "theorem swap (x y : Nat) : x + y = y + x := by rw [Nat.add_comm]";
    let invalid = "0".repeat(64);
    assert_eq!(check(swap, &invalid)["status"], "Incompatible");
    let first = check(swap, &digest);
    assert_eq!(first["status"], "Checked", "{first}");
    assert_eq!(first["evidence"]["targets"], json!(["swap"]));
    assert!(first["timing"]["open"].is_number());
    assert_eq!(check(swap, &invalid)["status"], "Incompatible");

    let bad = "theorem copy (α : Prop) (a : α) : α := by\r\n  exact α";
    let rejected = check(bad, &digest);
    assert_eq!(rejected["status"], "TypeError", "{rejected}");
    assert!(rejected["evidence"].is_null());
    let diagnostic = &rejected["diagnostics"][0];
    assert_eq!(diagnostic["start"], bad.rfind('α').unwrap());
    assert_eq!(diagnostic["end"], bad.len());
    for (src, status) in [
        (
            "theorem unfinished (P : Prop) : P := by sorry",
            "Incomplete",
        ),
        (
            "theorem trial (P : Prop) (p : P) : P := by exact?",
            "Unsupported",
        ),
        ("import Mathlib\n", "MissingImport"),
        ("import Lean\n", "Denied"),
        ("theorem bad : True := by\n\ttrivial", "SyntaxError"),
        (&"x".repeat(16385), "Limit"),
    ] {
        let reply = check(src, &digest);
        assert_eq!(reply["status"], status, "{reply}");
        assert!(reply["evidence"].is_null());
    }
    let assumed = check(
        "axiom premise : False\ntheorem conditional : False := premise",
        &digest,
    );
    assert_eq!(assumed["evidence"]["assumptions"], json!(["premise"]));
    let corrected = check(
        "theorem copy (α : Prop) (a : α) : α := by\n  exact a",
        &digest,
    );
    assert_eq!(corrected["status"], "Checked", "{corrected}");
    assert!(corrected["timing"]["open"].is_null());
    assert_eq!(corrected["evidence"]["assumptions"], json!([]));
}
