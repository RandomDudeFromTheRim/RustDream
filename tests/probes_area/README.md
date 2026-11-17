# Area transfer and z-level reduction

Compile `transfer.dme` in a scratch directory with its DM and DMM files.
DreamDaemon writes `result.txt` from `/world/New`. Run the same DMB with
`byond-dmb.exe transfer.dmb --auto --boot --quiet` in a separate scratch
directory. Compare both outputs with the captured `oracle.txt`.

The fields are registry lookup, transferred turf area, old maxz, new maxz,
new turf existence, and new turf area. DreamDaemon returned `1|1|1|2|1|1`.
The Rust reduction returned `1|0|1|1|0|0`. This isolates area-contents
mutation and map growth from the destination registry lookup.

Current Rust output matches DreamDaemon for transfer and for growth. The
original mismatch above records the pre-fix behavior. The game Overmap
transfer still needs a separate destination-area registration check.
