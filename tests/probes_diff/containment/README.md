# Runtime error containment

Run `run_diff.ps1 -Probe containment` from the differential harness.
DreamDaemon supplies the three return-value expectations. Its six runtime-error
message lines are in the generated `dd_stderr.txt` after a run (lines beginning
with `runtime error:`). To compare error text, boot a copy of the compiled probe
in a scratch directory and filter rustyond's stderr the same way.

The checks cover the value of `.` after a failing read, continued loop
iterations after CRASH, and continued proc-group initialization after an
initializer itself raises an error.
