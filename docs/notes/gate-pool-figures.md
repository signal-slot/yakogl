<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The gate's pool figures (plan #425, item 2)

The gate's CI machine counts in the pool file against the measured runs (8
vCPU, 61 cores for 30 machines, 2.6 times slower rows, 5-hour cancels), a
proposal for the figures, and what was not measured (plan #425).

What `tools/env/yakogl-gate.yaml` counts a CI machine as, against what the
gate's runs measured. No figure in the pool file is changed by this note: a
change needs the per-host CPU-pressure series of the slow runs, which the
logs of the runs do not hold (see "Not measured in those runs").

## Measured (workflow `gate`, 400 runs created 2026-11-30 17:09 to 2026-12-01 17:45 UTC)

- Each CI machine has 8 vCPUs and 12 GB; the pool counts it as
  `expected-vcpus: 2`, `expected-memory-gb: 4` (the `ci:` size block of the pool file
  keeps `vcpus: 8`, `memory-gb: 12`).
- CI machines were measured at 1.0 to 6.1 GiB resident; the 30 machines of
  one moment together used about 61 cores, about 2 per machine.
- 35 runs were cancelled by `timeout-minutes: 300` in the `check.sh` step.
  One of them (branch `connected/01a23143...`) had run 387 of about 696
  rows in 5 h. Its rows `host-test,gpu-powervr` and `host-test,gpu-vivante`
  took 2072 s and 2001 s; the same rows took 793 s in a full run that
  finished in 192 min (run 46578730304): 2.6 times slower for the same work.

## Reading

The count `expected-vcpus: 2` against 8 vCPUs per machine means a host takes
about four times as many CI machines as it has cores for if every machine
used its eight; the measured 2 cores per machine on average is what the
count is based on. The 2.6 times slowdown of the same rows is the sign of
hosts where the machines that run at once want more than the host has, in
the rows that use all eight vCPUs (cargo's test build and `host-test`
rows). The slowdown is therefore a property of how many machines run at
once together with which rows they are in, not of one run.

## Proposal (not applied)

Maximise finished runs per hour for the farm, not per machine:

- Keep `expected-memory-gb: 4`; the measured peak of 6.1 GiB is rare and the
  hosts' real memory was the limit on 2026-11-14.
- Do not lower parallelism inside `check.sh` for everyone, and do not raise
  the limit of 300 minutes: a run that needs more than that is the symptom.
- Raise `expected-vcpus` for CI only to the figure the host-level CPU
  pressure of the slow runs supports, and state the effect: each step up
  of 1 vCPU lowers the machines that run at once on a host by the ratio
  of the old figure to the new (2 to 3 means two thirds as many at once).
  Whether the finished runs per hour rise (fewer 2.6 times slowdowns, no
  cancelled run) or fall (fewer machines at once) is the number to
  measure, on at least 30 runs before and after.

## Not measured in those runs

The host each slow run was on, its CPU pressure (`/proc/pressure/cpu`),
swap and disk during the rows, and how many rows ran at once. The logs of
the runs measured above hold none of them.

Since then `tools/ci/host_notice.sh` reports host figures as a public
notice at a gate job's start and another at its end. Both give the runner
name, the image stamp, the number of CPUs and the cgroup CPU quota, total
memory, total and free swap, the CPU and memory pressure (PSI `some`,
60 s average and total), the load average and the work disk's free space.
The start notice adds the CPU model and clock. The end notice adds the
job's wall time, the pressure totals' increase over it, the share of that
time with CPU waiting, the steal, idle and iowait shares of CPU time and
the mean number of busy cores. The figures are those of the machine as its
own kernel sees it: the notices do not name the physical host or report
its CPU pressure, and do not say how many rows ran at once.
