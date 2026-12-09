<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Fixtures of tools/check_scope_readers_selftest.py

`repo/` is a miniature repository with a miniature `tools/check.sh` (the
calls the checker reads: `--scope-of`, `scope`, `tests_row`, `step`). Every
reader in it is reached. The other directories are laid over a copy of it:

- `doc-unreached/`: the self-test reads `docs/table.md` as it is today,
  and its row is in the `tools` scope only (commit c35b3702 in small).
- `include-unreached/`: a test target includes `shaders/words.txt` and opens
  `shaders/list.txt`, and no test row is in the `shaders` scope.
- `dir-unreached/`: a test target lists `shaders/sets` and reads each file
  in it, and no test row is in the `shaders` scope.

No file here is named `*selftest.sh`: tools/check_selftests.py would give it
a row of the real gate.
