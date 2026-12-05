# Retired: 9bc82915 i.MX8MP GLES3 slices

These slice records were measured on the Verdin i.MX8MP at commit 9bc82915.
They are kept for history, byte for byte, and were superseded by the
Armadillo-X2 campaign at commit 05769bf2 (see
`docs/es3/board-recipe-imx8mp.md`).

They sit in this subdirectory, outside the `*-imx8mp-gles3-*-rows*` glob on
purpose: `imx8mp-gles3-merge.py --check` fails when two slices name different
commits, so the campaign glob must see only the 05769bf2 slices.
