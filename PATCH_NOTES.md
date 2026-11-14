# Follow-up compile fix

The first `cargo check` exposed seven unresolved-name errors in `src/format/tables.rs`.

`xorjump9` and `parse_grid` were moved to `src/binary.rs`, but the extracted `tables` module did not import them. The module now imports:

```rust
use crate::binary::{parse_grid, xorjump9, Header, Reader};
```

The unused `use crate::bytecode::*;` was also removed from `tables.rs`.

No parser logic, opcode handling, or runtime behavior was changed by this fix.

The compiler output also showed warnings (including unreachable opcode match arms). Those were not changed in this pass: they are outside the missing-import fix and should be evaluated separately against the existing probes. This archive has not been recompiled in the preparation environment because `cargo`/`rustc` are unavailable here.
