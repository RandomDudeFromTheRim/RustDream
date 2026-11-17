# Runtime error containment

Run `run_diff.ps1 -Probe containment` from the differential harness.
DreamDaemon supplies the three return-value expectations. The committed
`oracle_errors.txt` records the six runtime-error message lines in order.
To compare error text, boot a copy of the compiled probe in a scratch
directory and filter stderr for lines beginning with `runtime error:`.

The checks cover the value of `.` after a failing read, continued loop
iterations after CRASH, and continued proc-group initialization after an
initializer itself raises an error.
