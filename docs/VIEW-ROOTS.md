# Native view ownership

BYOND 516.1667 source review; these findings are not a complete view audit.
Focused DreamDaemon comparisons are needed for every newly implemented case.

For the listed direct views, the value carries the owner identity in its data;
native retain, release and `refcount()` dispatch by the view tag to the owner's
counter (0x10224600, 0x10223d50, 0x10224340). These are not ordinary cached
user lists with a separate owning reference from the owner back to the view.

| Owner | verbs | overlays | underlays | vis_contents | vis_locs |
| --- | --- | --- | --- | --- | --- |
| obj | 0x12 | 0x34 | 0x35 | 0x4c | 0x4f |
| mob | 0x11 | 0x32 | 0x33 | 0x4d | 0x50 |
| area | 0x14 | 0x38 | 0x39 | not reviewed | not reviewed |
| turf | not reviewed | 0x36 | 0x37 | 0x4b | 0x4e |
| image | 0x43 | 0x40 | 0x41 | 0x54 | not reviewed |

Obj, mob, area and image tags in this table dispatch to their respective owner
counters; the turf tags use map lifetime rather than a counted movable owner.
Getter and assignment paths reviewed: 0x1015f460, 0x1015dc40, 0x10158f00,
0x1015b810, 0x10175f80 and 0x10176150. Vis views are version-gated.
Existing `varsroots` and `contentsroots` probes cover separate vars/contents
views; they do not prove these visual view cases.

Filters are a separate case. The obj/mob/area/image getter allocates an
independently counted 0x53 record carrying the owner identity and filter metadata
(0x1015f460, 0x1015dc40, 0x10158f00, 0x1015a070, 0x101f03d0).
The reviewed allocator does not retain an obj/mob/area/image owner, and
0x10224600 / 0x10223d50 count and release the record itself. List access consults
the owner's current appearance (0x1015c870). Whether and how explicit owner
deletion invalidates every such record, including after ID reuse, remains open;
do not infer it from the direct-view rules. Native comparisons are required.

`dir` has not been established as a view. Explicit deletion invalidation for
the direct view tags must also be checked per owner and alias path before using
these findings as a reclamation-completeness claim.

## Confirmed runtime blocker

`tests/probes_pending/viewroots` is a six-case live DD reduction outside the green
suite. Five cases fail: a returned obj overlays/underlays/verbs/vis view keeps its
owner alive on DD, but RustDream destroys the owner at the getter's exit. The
filters negative control passes: its separate record does not retain the owner.
Vis aliases additionally become non-lists here after the premature owner deletion.

This agrees with code: owner normalization is registered for vars/contents,
whereas visual getters return field/backing list IDs. Overlay backing lists are
stored in owner fields and pinned, with separate owner lookup metadata. Simply
normalizing those existing IDs would count the owner's own backing link as an
extra owner reference and create a permanent cycle.

The next fix needs a distinct external view value bound to (owner, view kind),
with a weak identity cache and separate internal backing storage. Reads and list
methods must resolve the owner's current data, including after replacement;
native API conversion must preserve the correct view kind. Completed owner
destruction must invalidate aliases and release their metadata without retargeting
stale values to another object. Test explicit deletion per kind before choosing
its behavior. Keep the independently counted filter record separate.

Do not enable default large-world reclamation while these five lifetime checks
fail. Pinning every backing list is not a substitute for native view ownership.
