# Confirmed missing interpreter scratch roots

This is a failing reduction, not part of the green regression total. Native
oracles are generated, never replaced with the runtime's result.

```powershell
.\tools\scripts\run_hidden.ps1 -Script tests/probes_diff/run_diff.ps1 `
  -Parameters @{ ProbeRoot='tests/probes_pending'; Probe='steproots'; Build='release' } `
  -Log logs/step-roots.txt
```

At `a9e3062` plus the diagnostic report, all five checks fail. During Cross,
DD still sees the temporary mover, while RustDream has already run its Del.
The count observed before detachment was 4 on DD and 2 on RustDream. After the
callback-argument fix (`396a095`), the mover survives inside Cross and the count
is 3, but all five complete comparisons still fail at that checkpoint. The new
invocation-root implementation makes all counts match 4 and passes the three
target-taking cases. Step/rand's later lifetime still differs. A universal Move
old-location gate is contradicted by `moveinterruption` and must not be used to
make this fixture pass. Native step can take a different pixel-offset Move route;
its precise remaining branch/lifetime difference remains unresolved. The exact
post-step lifetime differs between step/rand and the target-taking variants.
Two added named-local cases make the distinction explicit on this same map:
native step and direct Move return 0 and leave loc null after Cross detaches it;
the runtime moves it onto the destination. The expanded pack is 3/7. This is
over-retention. Source review found an oldloc gate on the unblocked native path,
but a blocked-slide path can bypass it; do not replace that distinction with a
coordinate-only edge exception or a universal guard.
Do not make these expectations positional, hand-maintained or runtime-derived.

The source-backed cause is two interpreter-invocation scratch Values omitted
from root enumeration. They are separate from frame cache/cache_key. Step's
operand is transferred into one of these slots; other opcodes replace/release
them. They clear at native return/sleep and are not part of suspended frame data.
Fixing only the synchronous call scope would give the wrong post-call lifetime.

See [the interpreter ownership rules](../../../docs/INTERPRETER-ROOTS.md) for the
reviewed native writers and the incomplete inventory. Keep large-world collapse
disabled until root coverage and destruction boundaries are established.
