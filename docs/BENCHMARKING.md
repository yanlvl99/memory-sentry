# Benchmark protocol

The aim is to determine whether lower resident memory is worth any extra interaction delay. Do not compare runs taken under different workloads.

## Repeatable A/B test

1. Start Spotify and keep the same game, browser tabs, and background apps open throughout the test.
2. Record whether the dashboard is enabled, the selected triggers and background delay, any manual role/tag limits, and whether the automatic update check is on. Enable **Debug mode** to capture per-process CPU estimates and applied limits.
3. Minimize Spotify for the selected delay plus at least 60 seconds, then restore it to the foreground. Measure from window focus until the first successful click/keyboard action. Record whether playback continued, whether the UI reloaded, whether the same page/view and state returned, and whether a temporary black screen appeared during restore. Repeat five times on each test PC.
4. Repeat with another workload and again after a fresh Spotify start. Do not change code or settings between comparable samples.
5. Compare the medians from step 3 across runs. Record any manual trim separately: it trims resident pages only and applies no cap, so it is not comparable to a capped episode.

## Interpreting metrics

- **Working set:** pages currently resident in physical memory for a process. Summing process working sets may double-count shared pages. A falling working set does not mean the pages were freed or decommitted.
- **Private working set:** private pages currently resident in physical RAM. This differs from private committed bytes and is shown by the dashboard when Windows provides the counter.
- **Commit size:** committed virtual memory. Trimming the working set should not reduce it; if it falls, something else changed. Commit size also says nothing about pagefile I/O — measure that with Windows performance counters if you need it.
- **Trimmed pages** can stay cached in RAM (standby/transition lists) and come back through a soft page fault. They are not automatically "swapped out".
- **CPU percentage:** an estimate based on process CPU-time deltas normalized to one logical processor, so 100% means one logical CPU fully busy. Short bursts may be averaged or missed by the sample interval.
- **Page-fault delta/rate:** changes in cumulative Windows page-fault counters; includes soft and hard faults and is not a direct disk-read counter.
- **Restore-operation duration:** time spent releasing caps back to the Windows default limits. It does not measure when Spotify accepts input, and it cannot establish that page faults caused any observed delay.
- **Restore-to-interaction time:** manually measured end-to-end recovery from window focus until the UI accepts input.

The behavior under test is the [episode policy](SERVER.md#current-behavior). Any audio interruption, persistent hang, or repeated long recovery is a reason to switch the dashboard to **Disabled**.

A lower working set with unchanged commit size is the expected outcome, not proof memory was released. A large rise in hard faults or pagefile I/O means the limit is too aggressive for that PC or workload.
