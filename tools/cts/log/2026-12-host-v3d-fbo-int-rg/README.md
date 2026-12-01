# Host dEQP-GLES3 `fbo` on GPU=v3d: fa85a835 vs 95f312f6, R/RG integer textures

**HOST-ONLY.** The library is built with the linux OSAL, which keeps the
command stream instead of executing it: every `glReadPixels` reads black and no
picture is compared. The statuses here are the library's API answers (framebuffer
completeness, GL errors) plus black-read-back verdicts, never render results.
What this directory shows is the completeness change of plan #383 (issue #1261):
the twelve R/RG integer textures (GL_R8I, R8UI, RG8I, RG8UI, R16I, R16UI, RG16I,
RG16UI, R32I, R32UI, RG32I, RG32UI) are complete colour attachments on the V3D.
Earlier figures of the same runs: `docs/notes/v3d-format-matrix.md` (G2),
commit `1e65e4c67`.

## What was run

| | before | after |
|---|---|---|
| yakogl commit | `fa85a835` | `95f312f6` (the integration tip) |
| VK-GL-CTS | `93bca018` (`93bca01861b0`), yakogl target patch applied | same |

CTS tree: `tools/cts/deps-env.sh --build HOST_DEQP_CTS`, passed as `CTS=`.
In a throwaway worktree of each commit, the script unedited:

    MODULE=gles3 GPU=v3d CTS=<VK-GL-CTS-host> tools/cts/host-deqp-run.sh dEQP-GLES3.functional.fbo

then `tools/cts/host-deqp-run.sh --compare-only=<before run>,<after run>`
(`compare.txt`; its first line is shortened to the run directory names). Both
runs began 2028 of 2028 cases, none not executed, no aborted chunk. At
`fa85a835` the capi manifest parsed, so no workaround was needed.

| | Pass | Fail | NotSupported | total |
|---|---|---|---|---|
| before | 561 | 1212 | 255 | 2028 |
| after | 573 | 1200 | 255 | 2028 |

`--compare`: 12 cases changed, all `Fail -> Pass`
(`fbo.completeness.renderable.texture.color0.{r8i,...,rg32ui}`), no other change.

## Files

- `before.status.txt`, `after.status.txt`: `<case> <status>`, one line per case,
  `LC_ALL=C sort`, from each run's `c_*.qpa` (`<Result StatusCode=`).
- `compare.txt`: the `--compare-only` output.
- `before.incomplete.txt`, `after.incomplete.txt`: the cases whose name is one of
  the twelve formats (a `.`/`_`-delimited token), whose status is not Pass, and
  whose log says `Framebuffer checked is incomplete`, `Received
  GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT.`, `// GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT
  returned` or `Framebuffer is not complete: ...INCOMPLETE_ATTACHMENT`; one line
  `<case> <that text>` each. Before: 12 `checked is incomplete` completeness
  cases (their Received text is shown) and 108 `returned` cases of
  `fbo.color.*`; after: none (the file is empty).

## Check it from the tree (coreutils/awk only, run from the repository root)

Every case that is Pass before and not Pass after (must print nothing):

    awk 'NR==FNR{b[$1]=$2;next} b[$1]=="Pass" && $2!="Pass"' tools/cts/log/2026-12-host-v3d-fbo-int-rg/before.status.txt tools/cts/log/2026-12-host-v3d-fbo-int-rg/after.status.txt

Output: *(nothing)*

Line counts of the incomplete lists:

    wc -l tools/cts/log/2026-12-host-v3d-fbo-int-rg/before.incomplete.txt tools/cts/log/2026-12-host-v3d-fbo-int-rg/after.incomplete.txt

Output:

```
  120 tools/cts/log/2026-12-host-v3d-fbo-int-rg/before.incomplete.txt
    0 tools/cts/log/2026-12-host-v3d-fbo-int-rg/after.incomplete.txt
  120 total
```
