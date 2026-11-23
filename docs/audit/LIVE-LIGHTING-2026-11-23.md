# Live lighting and input-delay investigation

The user reported several-minute ship lighting, delayed input/FNF notes and
stationary-looking projectiles. The release server was stopped after both
captures were flushed. Reports and server logs remain local under `logs/`;
they contain session data and are not committed.

## Captured evidence

| Capture | Duration | VM drain total / worst slice | Worst poll gap | HUD total |
|---|---:|---:|---:|---:|
| `playtest-round-profile.1795388995031.html` | 622.758 s | 415.709 s / 4.157 s | 4.166 s | 2.301 s |
| `playtest-round-profile.1795389174336.html` | 169.415 s | 123.922 s / 1.460 s | 1.477 s | 0.213 s |

Stage totals overlap; do not add VM drain to tick work. Network poll includes
intentional waiting. Command queue wait starts after decode/enqueue, so its
small value does not measure end-to-end player latency. The multi-second VM
slices postpone subsequent networking work despite a small displayed ping.
The captures establish these stalls, not an exact FNF animation diagnosis.

The first capture's 24,729 cooperative samples include 2,123 with
`light_source/update_corners` as leaf, 864 `refresh_values` and 749
`impacted_corners`. The second has 7,859 samples, including 1,172
`gas_mixture/share`, 659 `projectile/process_movement`, and 374
`light_source/update_corners`. There were 58,323 / 16,699 missed samples;
these counts are hotspot evidence, not precise CPU-time percentages.

Weird Route enters factory preparation at capture time 230.301 s. Suspended
outer route frames remain in 2,062 first-capture samples while reservation
and turf conversion run. The second capture has 788 such samples and 204
factory trace events, with resume/yield activity through 166.827 s. It reaches
factory construction and lighting but never records factory return or
teleport before shutdown. This is continuing expensive preparation; absence
of an outer resume event does not demonstrate a lost continuation.

## Rejected insertion experiment

The game's `lighting_source.dm` inserts corner datum keys into an association
table. `Lists::set` previously searched the entire item vector on every new
key, even when all entries were already associated. Growing a table this way
therefore performed a quadratic number of membership comparisons.

The experiment assumed every associated key was also a vector member. Review
found that named argument writes mutate materialized args vectors directly,
without clearing old associations. This can produce equal cardinalities with
different members, invalidating the shortcut. It was withdrawn in e458783.
A live DD follow-up rejects the original association write with args=bad index;
ours incorrectly accepts it. The known failing reproducer is retained under
tests/probes_pending/argsassoc, outside the passing suite, with its discrepancy
explicitly documented. No claim of corrected args behavior is made.

Four `listcorners` checks match live DD: datum-key insertion/update order,
duplicate removal, mixed/null-valued keys, and alias/Cut/reinsertion. The
fixture also exposes `/proc/bench`, which constructs 30,000 datum associations.
Three alternating release runs, including process startup and datum creation:

| | Run 1 | Run 2 | Run 3 | Median |
|---|---:|---:|---:|---:|
| Before | 0.579158 s | 0.572363 s | 0.552894 s | 0.572363 s |
| After | 0.079805 s | 0.080067 s | 0.083857 s | 0.080067 s |

This rejected experiment measured a 7.1x improvement for this workload, but
was not retained because of the correctness counterexample. Baseline executable was built at `e71452f`; candidate also includes
the unrelated HUD cursor merge `5a4ac73` (unused by this headless fixture).
Reproduce with release executables:

```
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Build release -Probe listcorners -Quiet
python tools/scripts/bench_tagscan.py before.exe target/release/byond-dmb.exe --dmb tests/probes_diff/listcorners/listcorners.dmb
```

## Retained batch-subtraction optimization

Source-reader evidence establishes that ordinary list subtraction removes one
last matching occurrence per RHS entry. The old implementation searched and
shifted the vector per entry. The new large-list path counts RHS multiplicity,
selects removals from the destination's end, then compacts once and forgets
associations for every removed key. It uses value equality rather than tree
rank, normalizes signed zero/null, and never matches NaN. Small lists, alists,
visual-content handling and detailed HUD removal tracing retain their old
paths. No list metadata or membership invariant is assumed.

Five live-DD cases in listsubtract cover duplicate counts, association removal
with surviving duplicate keys, aliases, self subtraction, mixed values and
missing keys. Three alternating release benchmark runs (30,000 items, removing
15,000), before any concurrent test builds:

| | Run 1 | Run 2 | Run 3 | Median |
|---|---:|---:|---:|---:|
| Before | 0.275017 s | 0.257448 s | 0.270674 s | 0.270674 s |
| After | 0.059060 s | 0.055453 s | 0.053549 s | 0.055453 s |

This is 4.9x for the fixture including process startup/list creation, not a
whole-game speedup. Use the benchmark command above with listsubtract.dmb.
The before executable is e71452f, and the candidate includes the later HUD
merges, which are unused by this headless fixture.

## Final validation

- Release build and cargo test --release -- --test-threads=1 pass: 235 tests.
- Full release differential suite: 2301 checks, 2250 PASS, zero FAIL, 51 N/A.
- Release hidden-client visualgraph matches DD for initial, moved and returned
  scenes, 160,000 pixels each, after the latest more-parity merge.
- The newest imported commit is 495b3e0; the merge is a2a4e16. It extends keyed
  screen membership to direct assignment and removes an obsolete wire unit
  test that treated duplicate screen placements as normal.

The final watched release boot of G:/Voidcrew-mothgen/tgstation.dmb reaches
MC init at tick 4558 after 86.150 s, with two runtime-error lines. It uses
watch_boot.py --build release --max-sec 240 --every 15 --until-mc 10000
(the tick limit is passed after --). Logs are retained locally under
logs/subtract-boot and logs/subtract-boot-watch.txt. The watcher stops its
process at MC init; serve.py status confirms no owned servers remain. This
is a regression check, not a controlled overall performance comparison.

## Remaining work

Replay ship lighting, Weird Route and FNF with the same capture settings to
measure the actual improvement. Remaining measured candidates include lighting
list differences, atmos work, GC/refcount walks and projectile processing;
do not change scheduling or drop their work based on sample counts alone.
Player animation, death buttons, portrait motion and projectile wire timing
still require their own focused evidence.

The merged `623bc8d` fixes a separate ordered HUD cursor bug after UI block
replacement. It does not replace the upstream keyed-screen insertion fix
`66fabcc`, and neither has been reverted. See the updated source-reader notes
in `FNF-SOURCE-2026-11-23.md` and `PERFORMANCE-SOURCE-2026-11-23.md`.

The reported shift-right-click exposing catch_clicks remains open. TG's
code/_onclick/click.dm defines a transparent, opaque-to-mouse screen catcher
and forwards ordinary clicks to a parsed turf. Its plane master is below
normal map planes. This establishes that the catcher is intentional; it does
not establish which hit-test/menu/appearance field diverges. Compare a real
DD context menu and the corresponding wire appearance before changing that
behavior; do not filter runtime names to conceal the symptom. Missing FNF
game-over buttons remain unresolved by this performance change.
