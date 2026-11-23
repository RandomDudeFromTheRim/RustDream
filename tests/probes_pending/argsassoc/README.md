# Known args association discrepancy

Discovered while reviewing the rejected lighting association-insertion shortcut.
Live DD 516.1667 raises `args=bad index`; the current runtime accepts these
association writes and returns 2. This is a recorded existing parity gap, not
a passing regression check. Keep the fixture for fixing special args-list
indexing; do not substitute the runtime's result as an oracle expectation.
