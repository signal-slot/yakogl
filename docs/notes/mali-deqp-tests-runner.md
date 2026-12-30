<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Running the `tests/mali_deqp_*` host tests: `tools/mali/run-deqp-tests.sh`

Plan #387's acceptance check c3 runs every `tests/mali_deqp_*` test with
the feature set its header names. A compiler train runs the byte-compare
tests of each step after its commit. The
script builds those command lines from the headers, so nobody has to
write them by hand.

## The test targets

A test target is a directory, `tests/mali_deqp_<group>/`, with a
`main.rs` and the modules `mali_deqp_<name>.rs` beside it. A test of a
module is named `mali_deqp_<name>::<test>` in the target, so one module
runs alone as

```text
cargo test <flags> --test <group> -- mali_deqp_<name>::
```

`<group>` is the directory's name. Every module needs a `mod` line in
`main.rs`: a file without one is not compiled and runs nothing. (The
script also accepts a single-file target, `tests/mali_deqp_<name>.rs`.)

Three modules whose names begin with `mali_deqp_` are in the shader NIR
target `tests/mali_snir/`, which the script does not run.

## The header it reads

The leading comment block of a target's `main.rs` (the `//` and blank
lines before the first other line) holds the line for all its modules

```text
//! cargo test <flags> --test <group>
```

The flags are the text between `cargo test ` and ` --test`. Targets with
the same flags go into one `cargo test <flags> --test a --test b ...`. A
target of which `--only` picks only some modules runs in an invocation of
its own, with their filters after `--`. If a `main.rs` has no such line in
its leading block, the script names the file on stderr, counts it as a
failure and leaves it out of the groups.

## Use

```text
tools/mali/run-deqp-tests.sh --list                     # print the invocations, run nothing
tools/mali/run-deqp-tests.sh --only 'tests/mali_deqp_d/mali_deqp_t3gap.rs'
tools/mali/run-deqp-tests.sh --only 'mali_deqp_vsloop*' --only 'mali_deqp_kfold.rs'
tools/mali/run-deqp-tests.sh --include-ignored          # adds -- --include-ignored
```

- `--only <glob>` can be given more than once. A glob matches a module's
  path (`tests/<group>/x.rs`, also `tests/x.rs`) or base name (`x.rs`),
  or a whole target (`<group>` or `tests/<group>/main.rs`). Quote it so
  the shell does not expand it.
- The last line is `N groups, M tests files, K failed`. K counts the groups
  whose `cargo test` failed plus the targets without a header. The exit code
  is 0 when K is 0 and 1 otherwise; a usage error exits 2. `--list` also
  prints the summary line, and a missing header makes it exit 1 too.
- Run it from anywhere: it changes to the repository root itself.

The script is not a row of `tools/check.sh`. The gate's Mali row runs its
own rows from the headers' `gate:` lines. The whole set takes a long time, so run it as
c3 asks or with `--only` for the modules a step touched, not as a local
habit (CLAUDE.md, "What to run locally").
