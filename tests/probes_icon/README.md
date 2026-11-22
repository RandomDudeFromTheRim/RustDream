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

`turnmap/` measures how dd.exe's `icon.Turn` picks source pixels at angles that are not
multiples of 90 (see the comment at the top of `turnmap.dm`). Measured so far: the
mapping is not a nearest-pixel inverse rotation for any centre or rounding rule tried,
not affine with floor rounding at all on 8x8 at 30 degrees, and `Turn(angle, 1)` gives
the same pixels as `Turn(angle)`.
