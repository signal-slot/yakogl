<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Documentation

What each place holds. Every file here describes the current state or a
design the code follows; there are no run logs or session diaries.

| Where | What |
| --- | --- |
| `*.md` (this directory) | Documents that cover the whole project: the CI gate, the source-form rule, standalone boot, the dEQP failure inventories (`es2-cts-failures.md`, `es3-cts-failures.md`: what fails now and why). |
| `es2/` | ES 2.0 board recipes. |
| `es3/` | ES 3.0: designs per feature, the board recipes, failure maps with their host repros, and the per-case tables the tools read (`*.tsv`, and the HOST-ONLY GC7000UL runs `host-gc-gles3-<sha8>/`, each with its `README.md`). |
| `online-shaderc/` | The on-board shader compiler: front end, IR, back ends, ISAs and ABIs. |
| `notes/` | Designs and findings that the code relies on (comments cite them), one file per subject (the GC7000's texture storage: `notes/gc-tiled-storage.md`). |
| `release/` | The release stage: building guide, checklist, audits, the public snapshot. |

There is no list of the files: each document says what it is in its own
first lines, a `# ` title and a summary paragraph under it (a `>` banner
between them is allowed). `docs/index.py` prints the index made from them
(path, title, summary; `docs/index.py | grep -i mali`, or
`docs/index.py 'docs/notes/pvr-*'`). Its output is not committed. A new
document touches only its own file; the gate refuses one without a title or
a summary (`docs/index_selftest.py`).

Elsewhere: a board result is its record, the slice under `tools/cts/log/`
(`tools/cts/log/README.md`); the stages are `ROADMAP.md`;
the driver's own documents are under `driver/docs/`; component notes sit next
to their code (`src/*_NOTES.md`, `src/*/*_NOTES.md`, `tools/*/README.md`).

## Where a new finding goes

- A board run: its slice under `tools/cts/log/` (the pull request adds that
  directory and nothing else), what it found in the commit message, and a
  comment on its GitHub issue. No figure of it goes into a document. No
  session file.
- A design, or a finding the code depends on: `notes/` (or next to the code),
  cited from the code. Its title and summary paragraph are its index entry.
- Open work and known defects: GitHub issues, never a file here.
- Anything else (how a run went, what was tried): the commit message.

## Removed records

Board-session records, investigations and diaries that only recorded past
runs were removed on 2026-10-16 (`docs/board-sessions/`,
`docs/investigations/`, the old per-session logs in `tools/cts/log/`, and
the old measurement log in `tools/cts/RESULTS.md`). `tools/cts/log/` has
held files again since e839242b (2026-10-27): the slices, as
`tools/cts/log/README.md` defines them. `tools/cts/RESULTS.md` and
`tools/cts/STATUS.md`, the hand-kept copies of the board results, were
removed in #25294. A board result exists only as its slice directory
under `tools/cts/log/` (`python3 -I tools/cts/slices.py state --board <b>`).
A note names a cause or a design and, where it rests on a run, the slice
directory; it copies no count, score or run commit. A measured value that
explains a design may stay without a run id. Comments that still name
a removed older record write it as
`ab43a20c5:<path>`. The Mali board captures (`tools/mali/board-ref/`) and
the last two session records were removed on 2026-10-26; comments name
them as `0dce654a8:<path>`. The excerpts the tests read are kept in
`tools/mali/board-dump/`.

These hashes, and every commit hash the docs, records and code comments
cite from before the first public commit, name commits of the non-public
working repository the project was developed in. They cannot be read in
the public repository (CONTRIBUTING.md, "Branches and commits").
