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

## Runtime correction and validation

The original six-case reduction exposed five premature owner destructions.
`tests/probes_diff/viewroots` now has 21 live-DD comparisons: 20 pass and one is
the matching native error for direct assignment to atom.verbs. Native getters
retain obj/mob/image owners through externally held direct views. Filters remain
independent and do not retain the owner.

Each runtime visual view has one canonical list ID bound to its owner and field.
External aliases normalize to the owner's counted identity. The exact builtin
field cache link is weak; storing that same view in a user field or ordinary list
still counts it, including a genuine user-created self-cycle. The reachability
walker traverses the native backing's children without inventing a self-reference.
Inverse vis operations can create backing data before a field read, so those
backings are also reached from the owner's native-view registry.

Overlays/underlays replacements mutate the canonical backing after capturing and
converting the source, preserving held aliases and self-assignment. The former
pinned temporary input list is gone. Completed owner deletion removes cache
fields, releases relation data, unregisters views/pins and makes tested aliases
null (isnull=1, islist=0, length=0). Verbs remain read-only as a property; their
live view supports the tested mutations. Native API type-tag conversion is a
separate remaining coverage gap, not established by these DM-only checks.

Offline disabled/enabled/guarded checks exceed 210,000 slots. Enabled modes
preserve five view-only owners, then reclaim all 261 visual objects and all 1,305
view entries after the last aliases end. A separate bounded boot fixture creates
the large heap in world.New, returns, then exercises the same lifecycle at tick 1;
both enabled modes finish tick 4 with zero pins/view-owner entries. These tests
do not establish production or hours-long memory stability, and the large-world
default gate remains unchanged.
