# In-process Lean checking on iOS

This is a standalone SwiftUI editor for the experimental Rust interface on the
`ce6935d2` base. Type a small Lean declaration, check it on the device, edit
and try again. The example uses the same [Rust entry points](../../leap/src/embedded.rs)
as the [command line client](../source-client/). No Lean executable, server or
network connection is needed at runtime.

**Only run trusted source against a trusted, immutable environment.** The
checker shares a process with the editor. Cancellation and deadlines are
cooperative. A worker thread provides no crash isolation. This experiment
does not provide a sandbox or support arbitrary Lean projects.

## Reproduce

1. On Linux, [prepare the environment](../source-client/README.md#prepare-the-data)
   from this branch using Lean 4.37.0. The script exports the modules, elaborator
   metadata and parser initializers from `Lean` and runs `leap-elab build-env`.
   An `Init`-only export misses parser initializers.
2. Transfer the resulting `package` directory to your Mac. Take the expected
   digest separately from your trusted build host's `package.sha256`.
   Keep the data immutable. The package used for testing was 649,808,658 bytes
   (about 620 MiB). Generated data, binaries and signing settings stay local.
3. On an Apple silicon Mac with Xcode, Python 3 and Rust (tested with 1.100.1),
   run these commands from this directory. Use absolute paths.

```sh
export RUSTUP_TOOLCHAIN=1.100.1
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
export LEAP_SOURCE_DIR=/path/to/package
export LEAP_SOURCE_DIGEST="$(cat /path/to/trusted/package.sha256)"

cargo test --release --locked
bash prepare.sh simulator
open LeapExample.xcodeproj
```

Select an arm64 iOS 17 or later simulator and press Run. For hardware, use
`bash prepare.sh device`, select your own signing team and a unique bundle ID
in Xcode, then run on the device. Running `bash prepare.sh` builds both targets.
Run the script again after changing Rust. Keep the generated `.local` folder out
of version control. To change packages, move that folder aside and rebuild.

For an automated run, choose an installed runtime and device type from
`xcrun simctl list`. Run this before changing the example's default bundle ID.

```sh
bash test-simulator.sh com.apple.CoreSimulator.SimRuntime.iOS-26-2 \
  com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro
```

The script creates a temporary simulator, runs the Debug app and checks all
eight revisions, then removes that simulator. The Rust bridge test also checks
pre-start cancellation, invalid requests, byte offsets, digest mismatches,
limits and recovery. To exercise the broader corpus without Xcode, follow
the [source client instructions](../source-client/README.md#run-the-client).

## What to try

| Example | Expected result |
| --- | --- |
| Rewrite | `rw [Nat.add_comm]` proves commutativity over `Nat`. |
| Wrong type | `exact P` supplies a proposition where a proof was required. |
| Corrected | `exact p` checks with the same declaration name on a new revision. |
| Unfinished | `sorry` returns `Incomplete`. |
| Unsupported tactic | `exact?` is outside the accepted syntax. |
| Missing import | `Mathlib` is absent from the snapshot. |
| With an axiom | The result explicitly lists the assumed `premise`. |
| Rewrite again | The proof checks without inheriting the axiom. |

## From source to the kernel

- [The Cargo dependency](Cargo.toml) disables the default host feature and
  enables `embedded`. The [bridge](src/lib.rs) opens the package once with
  `Environment::open` and authorizes only `Init` for direct imports. The
  [editor](Editor.swift) reserves a fresh cancellation token before dispatching
  each check off the main actor. Editing clears the result and cancels an
  outstanding revision. The editor waits for the checker to return.
- The session takes a complete UTF-8 source revision and rebuilds the mutable
  state on a fresh thread. Requests serialize. The
  [policy](../../leap/src/embedded/policy.rs) checks parsed syntax before
  elaboration. For the first example, follow `elab_command` to
  [`eval_tactic_step` and `tac_rewrite`](../../leap/src/elab/tactic.rs).
  This example exercises Leap's compiled Rust implementation of rewrite.
  It does not compile the submitted tactic into native code or demonstrate
  general interpretation of user metaprograms.
- [Evidence collection](../../leap/src/embedded/evidence.rs) visits dependencies
  and calls `Kernel::empty(NonZeroUsize::MIN)` and `check_finished` in process.
  A monitor forwards cancellation and the deadline to the kernel. This path
  requires no child worker, Linux-specific IPC, dynamic Lean plugin loading,
  libuv or CaDiCaL. The kernel crate is unchanged.
- The [mapped storage](../../leap/leap-sys/src/mmap.rs) uses the system page
  size and releases whole unused pages. An earlier build exhausted virtual
  address space on an iPad. The embedded [universe tables](../../leap/src/level.rs)
  now reserve at most 2²² entries each, down from 2³². A virtual reservation
  and the resident memory observed during a check measure different things.
- The time display separates initial opening and validation from the full
  session call, which includes reloading the imported state, elaboration,
  checking and export. Only a successful result includes evidence. The editor
  displays its size, selected targets, dependency count and assumptions.
  To keep the actual NDJSON, use the source client's `EVIDENCE_DIR` option.

The default limits include 16 KiB of source, 32 declarations, 2,048 dependencies,
8 MiB of evidence and a 12-second session deadline. Package opening has its own
90-second deadline. Executable extensions, custom elaborators and arbitrary
imports are outside this profile. A kernel check establishes the submitted
declarations relative to their assumptions. Applications that need to bind
a result to a separate claim must compare its intended statement and context.

## Repeat the measurements

Build the app in **Release** and launch without the debugger. Add
`--measure 1` as two launch arguments. Keep it in the foreground. The editor
runs Rewrite twelve times and writes `Documents/trial-1.json` in its own
container. Terminate and launch the app again with a new trial number.
Use a newly started process for each trial. Leave the filesystem caches alone.

With Xcode's command line tools you can run a trial on a paired device and
copy its result. Substitute your own local device and app identifiers.
Wait for “Finished trial 1” before the copy.

```sh
xcrun devicectl device process launch --device "$DEVICE" --terminate-existing -- "$APP_ID" --measure 1
xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
  --domain-identifier "$APP_ID" --source Documents/trial-1.json --destination trial-1.json
python3 summarize.py trial-*.json
```

Use separate directories for each device. The summary checks that each trial
had twelve successful revisions and exactly one environment open. The first
request includes package validation. The eleven repeat calls reuse the open
package and rebuild the session state. Request wall time runs from just before
the editor call until the reply is decoded. It excludes app launch. Internal
session timings come from the Rust report in microseconds. The dependency
phase includes both dependency traversal and the kernel call. Process CPU
time includes other threads. The footprint values come from the process's
`TASK_VM_INFO`, including its lifetime peak, and include the editor.

For a macOS command-line comparison on Apple silicon, run
`bash test-mac.sh /tmp/leap-results` with a **new** results directory after
preparing the environment. The CLI uses the same editor model and bridge,
without the SwiftUI view. Report these results separately from the phones
and tablets.

## Physical device results

The standalone Release app checked the following declaration on an M4 iPad Pro
and iPhone 17 Pro Max. Both devices ran OS 27.3.1. The build used Xcode 26.2
and Rust 1.100.1. Each of five launches made one first request and eleven
warm requests in the foreground. All 120 requests returned `Checked` with
53 dependencies, 64,046 bytes of evidence and no reported assumptions.

```lean
theorem swap (x y : Nat) :
    x + y = y + x := by
  rw [Nat.add_comm]
```

| Measurement | M4 iPad Pro | iPhone 17 Pro Max |
| --- | ---: | ---: |
| Median first request, 5 launches | 1,437.34 ms | 1,464.39 ms |
| Median package open and validation | 1,212.47 ms | 1,258.24 ms |
| Median warm request, 55 calls | 214.12 ms | 199.73 ms |
| Warm request range | 210.39–218.06 ms | 186.99–208.94 ms |
| Median warm process CPU | 215.37 ms | 200.74 ms |
| Median warm session load | 199.55 ms | 187.52 ms |
| Median warm elaboration | 0.57 ms | 0.52 ms |
| Median warm dependencies and kernel | 0.97 ms | 0.96 ms |
| Median warm export | 0.61 ms | 0.61 ms |
| Median initial footprint | 18.08 MiB | 16.36 MiB |
| Median peak footprint per process | 155.17 MiB | 152.78 MiB |
| Largest process peak observed | 155.63 MiB | 152.97 MiB |

Session load dominated the repeat time for this short declaration. It includes
reconstructing state from the package. The full request also includes scheduling,
cleanup and bridging. Independently calculated medians need not add up.
These measurements cover one `Init` theorem. Larger imports, other tactics and
concurrent workloads can change both time and memory.
