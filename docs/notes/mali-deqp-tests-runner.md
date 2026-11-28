# Running the `tests/mali_deqp_*` tests: `tools/mali/run-deqp-tests.sh`

Plan #387 has more than 60 byte-compare tests, `tests/mali_deqp_*.rs`. Each
header holds its command line, for example

    //! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_arith

The script reads that line from every file, groups files with the same flags
into one `cargo test <flags> --test a --test b ...` and runs the groups.

    tools/mali/run-deqp-tests.sh                      # every file
    tools/mali/run-deqp-tests.sh --list               # print, run nothing
    tools/mali/run-deqp-tests.sh --only 'mali_deqp_t3*'   # glob, repeatable
    tools/mali/run-deqp-tests.sh --include-ignored    # `-- --include-ignored`

`--only` matches the file name or the `tests/...` path. A file with no
`//! cargo test <flags>` header is reported on stderr and counts as failed.
The last line is `N groups, M tests files, K failed`; the exit code is 0 only
with K = 0 (2 for a usage error or no matching file).

Use it after a compiler step's commit to run that step's byte-compare tests
(`--only` with the files of the step). It is not part of `tools/check.sh`
and the whole set is not run locally (CLAUDE.md); CI runs the gate rows.
