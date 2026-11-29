<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Running the `tests/mali_deqp_*` host tests: `tools/mali/run-deqp-tests.sh`

Plan #387's acceptance check c3 runs every `tests/mali_deqp_*.rs` (82
files on 2026-11-29) with the feature set its header names. A compiler
train runs the byte-compare tests of each step after its commit. The
script builds those command lines from the headers, so nobody has to
write them by hand.

## The header it reads

Each file's leading comment block (the `//` and blank lines before the
first other line) holds one line

```text
//! cargo test <flags> --test <name>
```

The flags are the text between `cargo test ` and ` --test`. Today every
file has `--no-default-features --features
host-test,gpu-mali,shaderc-online,no-shader-table`. Files with the same
flags go into one `cargo test <flags> --test a --test b ...`, in file-name
order, so the whole set is one group today. If a file has no such line
in its leading block, the script names the file on stderr, counts it as a
failure and leaves it out of the groups.

## Use

```text
tools/mali/run-deqp-tests.sh --list                     # print the invocations, run nothing
tools/mali/run-deqp-tests.sh --only 'tests/mali_deqp_t3gap.rs'
tools/mali/run-deqp-tests.sh --only 'mali_deqp_vsloop*' --only 'mali_deqp_kfold.rs'
tools/mali/run-deqp-tests.sh --include-ignored          # adds -- --include-ignored
```

- `--only <glob>` can be given more than once. A glob matches the path
  (`tests/x.rs`) or the base name (`x.rs`). Quote it so the shell does
  not expand it.
- The last line is `N groups, M tests files, K failed`. K counts the groups
  whose `cargo test` failed plus the files without a header. The exit code
  is 0 when K is 0 and 1 otherwise; a usage error exits 2. `--list` also
  prints the summary line, and a missing header makes it exit 1 too.
- Run it from anywhere: it changes to the repository root itself.

The script is not a row of `tools/check.sh`. The gate's Mali row runs its
own list of these files. The whole set takes a long time, so run it as
c3 asks or with `--only` for the files a step touched, not as a local
habit (CLAUDE.md, "What to run locally").
