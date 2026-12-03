# Invocation scratch ownership

These source-derived cases check native A/B operand ownership during and after
overloaded binary calls, numeric Mod/Pow preserving earlier B, numeric compound
shift/modulo, null compound-add transfer, list mutation, same-frame error/throw
catch, nested return, and sleeping-frame cleanup. They complement the mapped
step fixture rather than changing its expectations.

Behavioral source references and unresolved specialized branches are recorded
in [INTERPRETER-ROOTS.md](../../../docs/INTERPRETER-ROOTS.md). Oracle values are
generated from the same DM source by DreamDaemon.
