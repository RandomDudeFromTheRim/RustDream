# IconBlend reproduction

Compile `icon.dme` with BYOND 516 DreamMaker and run the resulting DMB
with DreamDaemon from this directory. DreamDaemon appends to
`oracle_icon.txt`; start with an empty output file when regenerating
the expected output. The PNGs are a 2×2 opaque blue base and a 1×1
opaque red source.

The captured result records the starting color, three base pixels
after the blend at (2, 1), and the unchanged source pixel.
The DMI case selects the second state from a two-state atlas, reports
its size and starting color, and blends at the default position.
This exercises the same state selection and default blend coordinates as
the game's holographic-window initializer.

Run the resulting DMB with `byond-dmb.exe icon.dmb --auto --boot --quiet`
to reproduce the current unimplemented opcode 0x119 error. This
standalone probe stays outside the passing differential suite until the
runtime supports the operation.
