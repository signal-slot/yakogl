<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# How `slices.py state` reads a not-pass-only rerun slice

A slice with `listed=notpass` names only the cases that did not pass. When it
is the i.MX8MP / Armadillo-X2 count table's slice and its `scope=` names the
tree rows it ran (`rows 9, 21 and 53 of tools/cts/imx8mp-gles3-tree.txt ...`),
`tools/cts/slices.py` reads it over those rows as a whole result: every case
of the rows' list that the slice does not name passed at the slice's commit.
So such a rerun may be newer than a `listed=all` slice of the same rows, at
another commit, and still be read as part of one state.

## What `state` is for

`state` is the current result of a board and set: each case takes its status
from the newest slice that has it (`tools/cts/log/README.md`, "Reading the
results"). A rerun of some rows at a later commit is therefore part of the
state, and the `commits:` line names every commit a case comes from. The
result of one campaign at one commit is a different view: the campaign's own
tools read only the slices of the commit `tools/cts/imx8mp-gles3-campaign.txt`
declares (`imx8mp-gles3-merge.py`, `imx8mp-gles3-report.py`).

## Why the scope makes the unnamed cases a Pass

The count table (`results.tsv`, `tools/board.sh imx8mp|x2 tree`) has one line
per row it ran, with the counts and the names of every failing case of that
row; `slices.py cases` writes from it the not-pass cases of those rows, cut to
the mustpass list. Within the rows that ran, a case it does not name passed.
Outside them the slice says nothing. `scope=` is the slice's own statement of
the rows that ran, so it is the boundary:

- rows are counted from 1 over the tree's non-comment lines (row N is
  entry N-1), the form `imx8mp-gles3-slice.py` writes; a row list is `N`,
  `A-B`, joined by `,` and `and`;
- the rows' cases are the list cases their filters select
  (`imx8mp-gles3-merge.py`'s `entry_cases`, the same code the count table's
  reader uses), with `tools/cts/gles3-mustpass.txt` for the GLES3 tree and
  `gles2-mustpass.txt` for the GLES2 tree;
- the slice's not-pass cases keep their status; the other cases of the rows
  are `Pass` from the slice, at its commit.

The view says it: after the slice list, `state` prints one line per slice
read this way, naming its rows and its commit.

## What is still refused

- A `listed=notpass` slice newer than a `listed=all` one whose `scope=` names
  no rows of a count-table tree (free text, another tree, the AM62P
  `notpass` slices): the cases it passed are not named, so the view exits 1
  as before.
- A scope that names a row the tree lacks, or rows that do not contain every
  case the slice names: the scope is then not the rows it ran (exit 1).

Slices whose scope does not name count-table rows are read as before, so the
views of the other boards do not change. The self-test is
`tools/cts/slices-selftest.sh` on `tools/cts/testdata/slices-notpass-overlay/`.
