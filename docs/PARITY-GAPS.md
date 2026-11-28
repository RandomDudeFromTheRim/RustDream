# Parity gap inventory

Keep source-confirmed incomplete behavior separate from observed mismatches and
untested cases. A green corpus is regression evidence, not complete engine coverage.
This index is generic to rustyond; game-specific investigations belong outside git.

## Source-confirmed incomplete behavior (reviewed 2026-11-28)

| Area | Current implementation | Owning source |
|---|---|---|
| Automatic walking | The walk-family opcode branch accepts starts/stops but does not drive movement. Ordinary `step()` and client movement use other paths. | `src/runtime/execute.rs`, `if is_walk` |
| World reboot | The built-in diagnoses the missing reload/reconnect action and leaves the world running. | `src/runtime/lifecycle.rs`, `world_builtin`, `Reboot` |
| Configured bans | Built-in `world/IsBanned` returns null, with a diagnostic when the ban config is populated. A DM override is a separate path. | `src/runtime/lifecycle.rs`, `world_builtin`, `IsBanned` |
| JSON decoder | Optional flags are discarded and the input goes through a strict JSON parser. The special `__number__` object is already implemented; older status text claiming otherwise was stale. | `src/runtime/execute.rs`, `0x139 / 0x168`; `src/runtime/json.rs`, `json_raw_to_val` |

Other entries in [Runtime status](RUNTIME-STATUS.md#known-gaps) and
[Network TODO](NETWORK-TODO.md) remain leads until their owning code is rechecked.
Do not promote an old symptom, a TODO comment, or an untested wire branch to a
confirmed current bug. In particular, the network document contains historical
follow-ups that later commits may already cover.

## Refresh test evidence in one report

Run a release build and the two suites, then collect their generated TSV files:

```powershell
.\tools\cargo.ps1 build --release
powershell -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Build release -ReuseOracle -Quiet
python tests/opendream/run_od.py -j 4
python tools/scripts/parity_inventory.py
```

The report defaults to ignored `logs/parity/inventory.md`. It lists failure cases
and counts N/A/compile/flag exclusions separately. It checks timestamps against the
release executable and records the checkout revision and dirty state. These checks
detect some stale inputs; they cannot prove which build generated a copied result.
Use full-suite outputs: a focused differential run overwrites `results.tsv` with
only that subset. `--diff-results` and `--od-results` accept preserved snapshots.
Generated reports and native output must stay out of commits.

## Current mismatches (release, 2026-11-28)

The full differential suite passes 2,478 checks with 57 exclusions and no failures.
The OpenDream corpus gives 473 PASS, 1 FAIL_ERR, 2 FAIL_MSG, 1 NA_ORACLE,
47 SKIP_COMPILE and 169 SKIP_FLAG. All three failures also reproduce on the saved
`8981e2a` release from before the allocation changes:

| Check | Observed difference | State |
|---|---|---|
| `Builtins/caller.dm` | Native completes; rustyond asserts `expected RunTest got New`. | Existing mismatch; source diagnosis pending. |
| `Text/StringInterpolation7.dm` | Both error, at different article/proper-name assertions. | Existing mismatch; review intended compatibility policy before fixing. |
| `Text/StringInterpolation8.dm` | Both error, at different object/datum stringify assertions. | Existing mismatch; review intended compatibility policy before fixing. |
| `tests/live/check_animation_sequences.py` | Native passes continuation/parallel checks; both baseline and candidate fail those two checks. All three pixel checks pass. | Existing live mismatch; wire/source diagnosis pending. |

These failures remain failures in the harnesses. No expectation was weakened or
case suppressed. The live runner and corpus runner accept `--exe PATH` to repeat
checks against a saved baseline without swapping the active release executable.

## What the tests still cannot establish

- A matching error is N/A rather than a successful behavior check. Compile and
  flag skips leave those cases uncovered.
- Corpus failures can include intentional compatibility policy differences;
  inspect the test and engine source before deciding to change runtime behavior.
- Live publication, visual state and input-to-frame latency require the hidden
  client regressions and a release round capture. Proc return values alone cannot
  validate them.
- Refcount root completeness and native-holder invalidation require a source
  audit alongside lifecycle regressions. Faster enumeration does not establish
  correctness of every root category.
