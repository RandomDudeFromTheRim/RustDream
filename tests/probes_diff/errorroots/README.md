# Runtime-error root lifetime

Native world.Error runs synchronously before cleaning up the failing invocation's
frame, stack and A/B owners. A caller catch instead receives the exception after
the failed invocation unwinds. This fixture forces collection inside world.Error
and observes values held by B, a failed argument, cache and an outer operand stack.
It also checks the handler's usr context, an immediate spawn's independent parent
locals, and the original exception holder alongside its handler argument copy.
All eight expectations come from DreamDaemon.

Source: catch/dispatch `0x10153496`, handler ExecProc `0x101567c0`, common cleanup
`0x1015364e`/`0x10153657`, frame destruction `0x10158980`.
