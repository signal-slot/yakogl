uboot-s2e (plan #408), NanoPC-T6 from U-Boot through the lease console route, images at origin/main c9cd9fdd2.
Step 0: Armbian answered over ssh; /boot/yakogl was already absent (s1e's staging had been cleared, /boot's directory mtime 2026-12-04 16:18 UTC); no s1e fingerprint on this machine, nothing to undo.
Runs: 20261204-163732-t6-uboot-go gl_test try 1: code 4 (autoboot missed: the adapter stream stopped after U-Boot's Model: line, Linux booted). Undo, stage again.
      20261204-164107-t6-uboot-go gl_test try 2: prompt reached, five answers as expected, go entered; stream stopped after "## Starting application"; Linux back (new boot_id) <=17 s after go; judge code 10 (no login in transcript), VERDICT gl_test FAIL (4 of 4) = nothing captured.
Session stopped. triangle and the dEQP-GLES2 rows not run (no row image was built: the session stopped at gl_test). stage.sh undo exit 0, /boot stock.
