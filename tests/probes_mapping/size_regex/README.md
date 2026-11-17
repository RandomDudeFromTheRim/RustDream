# Ship template bounds reduction

The probe now runs as `size_regex` in the differential harness. Its bytecode
uses the production DMM reader expression. DreamDaemon 516.1667 and Rust
both report `1|aa|1|2|2` after regex support. The original Rust result was
`0||0|0|0`. The `regex` suite also covers all four production reader patterns.
