# The gate pool's figures for a CI machine (expected-vcpus 2, expected-memory-gb 5)

Plan #425, item 2: no gate run may end at the 300-minute limit. The file is
`tools/env/yakogl-gate.yaml`; it is applied by a person or connected's image
builder, never by a task (`orion pool apply`).

## Measurements

- A CI machine has 8 vCPUs and 12 GB. Before this change the pool counted it
  as `expected-vcpus: 2`, `expected-memory-gb: 4` (the pool-wide figures, meant
  for a farm task).
- Measured resident memory of CI machines: 1.0-6.1 GiB, file cache included.
  The 30 of them running together used about 61 cores (about 2 each).
- orion's `cpu_pressure` is PSI `some` avg60 x 100. Above 2000 a host makes no
  new machine, so hosts filled until just under 20 % of CPU time was waiting.
- Gate runs, 400 created 2026-11-30 17:09 - 2026-12-01 17:45 UTC: a run on a
  slow host stayed slow for the whole job. 81 % of long runs on slow hosts hit
  `timeout-minutes: 300`, against 4 % on fast hosts. The same rows
  (`host-test,gpu-powervr` and `host-test,gpu-vivante`) took 2072 s and 2001 s
  on a slow host and 793 s in a full run that finished in 192 min: 2.6 times.
- Average demand: about 31 CI machines at once.

## Model

Let M be the memory orion counts as available on the hosts for machines. The
number of machines a host admits is bounded by counted memory, `M / m`, and by
counted CPU. Counted CPU is not the binding count at 2 vCPUs.

| counted per CI machine | machines at once (relative to 4 GB) | note |
|---|---|---|
| 2 vCPU / 4 GB (before) | 1.00 (about 49) | fills hosts to PSI 2000 |
| 2 vCPU / 5 GB (this change) | 0.80 (about 39) | above demand 31 |
| 4 vCPU / 7 GB (rejected) | 0.57 (about 28) | below demand 31, queue grows |

The absolute counts follow from the rejected option's figure: 28 machines at
7 GB puts the usable memory at about 196 GB, so 4 GB admits about 49 and 5 GB
about 39. These are derived, not read from orion; the first check below
replaces them with measured ones.

Effect on how many CI machines run at once: fewer (about 49 down to about 39
at most; at the demand of about 31 the cap is not reached, so the typical
count is unchanged and only the bursts are cut).

Effect on runs finished per hour across the farm: a run on a host below
PSI 2000 takes about 1/2.6 of the time of one above it, and a run that hits
300 minutes finishes nothing. Capping at 39 keeps the cap above the demand,
so the queue stays empty and finished runs per hour stay at least equal; the
gain is the 35 of 400 runs (196 machine-hours) that were cancelled at the limit.

## How to verify after it is applied

1. `orion pool show yakogl` (or the server's pool listing) shows the CI
   figures 2 / 5.
2. Over 24 h, the largest number of CI machines at once is at most about 39
   and the median is near 31 (orion's machine list with timestamps).
3. Host `cpu_pressure` at job start stays below 2000, and the gate probe's
   load record (`tools/env/gate-probe.sh`) shows no job with a rows-time ratio
   near 2.6 for `host-test,gpu-powervr`.
4. No gate run is cancelled at the 300-minute limit across at least 30 runs;
   the queue (jobs waiting for a machine) does not grow. If it does, raise to
   2 / 4.5 and re-measure; do not change `timeout-minutes`.
