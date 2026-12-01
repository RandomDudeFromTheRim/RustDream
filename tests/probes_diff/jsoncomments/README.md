# JSON comment flags

Native behavior reviewed at decoder entry `0x10135cd0`, opcode dispatch
`0x10152841`, scanner `0x10177150`, and error/report wrapper `0x10158d10` in the
separate byond-re workspace. This fixture verifies the behavior against DD 516.1667.

Omitted flags enable comments (2); explicit zero disables them. Strict mode (1)
does not imply comment support. Line and block comments are whitespace outside
strings. Line comments end at LF/EOF; block comments end at the first closing
delimiter. Trailing top-level values produce null rather than joining tokens.

An unterminated native block comment can scan beyond the input terminator. Its
error suffix may contain unrelated adjacent memory. The caught-error check
compares the error class prefix; unhandled cases require both engines to error.
RustDream diagnoses the malformed input without reproducing the invalid read.

This does not cover the still-incomplete permissive grammar: single-quoted or bare
strings/keys, non-string keys, extended numbers and the native recursion bound.
