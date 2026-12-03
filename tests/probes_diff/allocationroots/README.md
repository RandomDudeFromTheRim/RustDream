# Allocation and pending constructor arguments

Native allocation creates one owning reference before running class initializers.
The initializer frame has its own src reference. After initialization, allocation
ownership transfers to the New result slot; pending caller arguments transfer to
the constructor frame, which independently owns src. Explicit deletion still works.

This checks constructor counts, an argument inspected from a nested initializer
constructor while only the pending call owns it, initialized list payloads, and
constructor deletion. The observer uses a list/new initializer supported by DM;
arbitrary function calls and src reads are not valid field default expressions.
Source: `0x1014c0e4`, `0x10167940`, `0x1020fdc0`, `0x10210530`, `0x10206b60`,
`0x10156890`, `0x1022a740`. Expectations are live DreamDaemon output.
