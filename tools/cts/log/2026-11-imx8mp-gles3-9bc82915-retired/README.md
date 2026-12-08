# Retired: the 9bc82915 i.MX8MP GLES3 slices (Verdin)

These slice directories are Verdin iMX8M Plus records measured at commit
9bc82915. They are kept for history and were superseded by the Armadillo-X2
campaign at commit 05769bf2 (docs/es3/board-recipe-imx8mp.md). They are
unchanged, byte for byte; only their directory moved.

They sit one level down on purpose: the campaign glob
`tools/cts/log/*-imx8mp-gles3-*-rows*` must not match them, because
`imx8mp-gles3-merge.py --check` fails when the slices name two commits.
