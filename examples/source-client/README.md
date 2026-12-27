# In-process Lean source checking

The standalone Cargo project uses the public `leap_elab::embedded` API. The default Leap build keeps the Linux host tools. This client disables the default features and enables `embedded`. Its executable needs the prepared data and no Lean installation. Build it with a 64-bit Rust toolchain on a supported Unix target.

## Prepare the data

Use a Linux checkout with the repository's pinned Lean and Rust toolchains and the host build prerequisites. From this example directory run the following commands. The output path must be new. Allow several GiB of temporary space for generating the module export and building the tools.

```sh
bash prepare.sh /tmp/lean-inputs
export LEAP_SOURCE_DIR=/tmp/lean-inputs/package
export LEAP_SOURCE_DIGEST="$(cat /tmp/lean-inputs/package.sha256)"
```

The package contains a parser export and a complete eager snapshot including elaborator metadata. A snapshot of just Init lacks parser initializers. Regenerate the package when the metadata schema or Lean revision changes. The environment stamp can vary across builds. Record the trusted digest for each build and deliver it independently of the data it authenticates. Recomputing the expected digest at the point of use would accept changed data.

Copy the package to read-only storage on the target and adjust `LEAP_SOURCE_DIR`. For this experiment the caller must trust both the data producer and the source. Keep the package immutable while in use. The loader retains validated file handles, checks metadata, and binds every report to the approved digest. This is not a sandbox against hostile input or concurrent in-place modification.

## Run the client

```sh
cargo +1.100.1 test --release --locked --test source -- --test-threads=1
cargo +1.100.1 run --release --locked -- "$LEAP_SOURCE_DIR" "$LEAP_SOURCE_DIGEST" \
  ../../leap/tests/source/Direct.lean ../../leap/tests/source/Pair.lean
```

Pass `Wrong.lean` between two copies of `Pair.lean` to see a type error and a clean recovery in one process. The client exits unsuccessfully if any input failed. To keep checked bundles, set `EVIDENCE_DIR` to a new directory path. It will contain one file per successful revision, numbered from zero. Reusing a directory fails before checking any files.

## Caller contract

- Open one `Environment` with a digest, permitted direct imports, a cancellation token and a deadline. Include Init for files using the implicit prelude. Record `BUILD`, `LEAN`, `REVISION`, the package digest, import policy and client build with results.
- Pass one complete UTF-8 source revision to `environment.session().check(request)` off the UI thread. Every session reconstructs its own mutable state. Calls serialize while sharing the kernel. Give each request a fresh token and retain a clone to call `cancel()`. Wait for the call to return before reporting that work stopped.
- The parser accepts a restricted set of plain declarations, including definitions, theorems and axioms. Supported proof forms include terms, constructor blocks and exact. Arbitrary commands, extensions, meta imports, external artifacts and executable plugins are outside this mode. Preserve unsupported and missing capabilities as distinct outcomes.
- Diagnostics use half-open byte ranges in the original text, including CRLF. A request larger than its source bound is refused without hashing the source. All limits are capped by `Limits::default()`. Cancellation and timeouts are cooperative. They do not guarantee a hard wall time or resident memory limit.
- Only `Checked` includes evidence. It means the submitted declarations passed the kernel. An empty target list selects all local declarations. Otherwise the exported data and assumptions cover the selected roots, after settling the whole file. The report includes the effective imports and the original request identity.
- Treat the NDJSON as a candidate for independent replay. Before attributing a result to a claim, check the approved type and any relevant definition bodies, the dependency closure, permitted axioms, build identity and the current revision. A valid proof can answer a different question. Never turn unavailable replay or unapproved assumptions into unconditional acceptance.
