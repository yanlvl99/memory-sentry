# Benchmark protocol

For contributors measuring whether lower memory in use is worth any extra delay when Spotify
comes back. Do not compare runs taken under different workloads.

## Repeatable A/B test

1. Start Spotify. Keep the same game, browser tabs and background apps open throughout.
2. Record the setup: enabled or disabled, the selected background states and delay, any limits
   you set yourself, and whether the automatic update check is on. Turn on **Debug mode** to
   capture per-process CPU estimates and applied limits.
3. Minimize Spotify for the selected delay plus at least 60 seconds, then bring it back.
   Measure from window focus until the first successful click or key press. Record whether
   playback continued, whether the UI reloaded, whether the same page and state returned, and
   whether a temporary black screen appeared. Repeat five times on each test PC.
4. Repeat with another workload, and again after a fresh Spotify start. Do not change code or
   settings between comparable samples.
5. Compare the medians from step 3 across runs. Record a manual **Release memory now**
   separately: it releases memory once and sets no limit, so it is not comparable to a limited
   background period.

## Reading the numbers

- **Working set:** pages currently in physical memory for a process. Adding up process working
  sets can double-count shared pages. A falling working set does not mean pages were freed or
  decommitted.
- **Private working set:** private pages currently in RAM. This differs from private committed
  bytes, and is shown when Windows provides the counter.
- **Commit size:** committed virtual memory. Limiting the working set should not reduce it; if
  it falls, something else changed. Commit size also says nothing about pagefile I/O — measure
  that with Windows performance counters if you need it.
- **Released pages** can stay cached in RAM and come back through a soft page fault. They are
  not automatically "swapped out".
- **CPU percentage:** an estimate from process CPU-time changes, scaled to one logical
  processor, so 100% means one logical CPU fully busy. Short bursts may be averaged or missed.
- **Page faults:** changes in the Windows page-fault counters, soft and hard faults together.
  Not a direct disk-read counter.
- **Time to release limits:** how long releasing limits back to the Windows defaults took. It
  does not measure when Spotify accepts input, and cannot show that page faults caused a delay.
- **Restore-to-interaction time:** the manually measured time from window focus until the UI
  accepts input.

The behavior under test is [when limits apply](SERVER.md#when-limits-apply). Any audio
interruption, persistent hang or repeated long recovery is a reason to select **Disabled**.

A lower working set with unchanged commit size is the expected outcome, not proof memory was
released. A large rise in hard faults or pagefile I/O means the limit is too aggressive for
that PC or workload.
