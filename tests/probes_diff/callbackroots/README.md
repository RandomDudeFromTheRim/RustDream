# Native builtin argument ownership

Default Enter/Exit dispatch retains copied argument Values across nested DM
Cross/Uncross calls. These cases measure the count before detachment and survival
after the callback clears its argument and location, then forces collection.
The temporary in T3 comes from a returned factory call, so that factory's
interpreter scratch roots have already ended.

Native source: `0x10132490`, hardcoded dispatch `0x10132550`/`0x10137180`,
EnterDefault `0x10184e70`, ExitDefault `0x10185270`, callback helpers
`0x10184de0`/`0x10184540`. The argument buffer owns Values; this does not assert
an extra receiver retain or ownership of future live-iterator participants.

The different step-expression scratch-lifetime mismatch remains recorded in
`tests/probes_pending/steproots`; these checks do not replace those expectations.
