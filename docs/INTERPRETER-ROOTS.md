# Interpreter scratch roots

BYOND 516.1667 source review. These are behavioral findings, not a complete
opcode specification. Confirm changes with focused DreamDaemon comparisons.

## Lifetime and ownership

Each active interpreter invocation has two owning scratch values, called A and B
here. They are separate from the frame's cache and cache-key values. Nested DM
calls have their own scratch values; the caller's values remain live during the
nested call. The native root visitor includes both scratch values for active
frames (0x10171d70). Explicit deletion can invalidate tracked scratch references
through the reference-erasure pass (0x10155d10, 0x10156440).

Replacing a scratch value releases its previous reference. Moving a popped
stack value into a scratch slot transfers its existing ownership. A copied value
is retained before the old value is released (Value_Assign, 0x10223cf0).
Both scratch values are cleared when the interpreter invocation exits, including
when it suspends for sleep; they are not copied into the suspended frame
(0x10149753, 0x10153657, 0x10155090). They can remain live after an individual
instruction until a later writer replaces them.

The frame cache and cache key are separate owning, reference-counted values.
Replacing either releases its previous value, and frame teardown clears both
(0x1012fef0, 0x101589c0). The root visitor includes both; explicit deletion can
erase references held there (0x10171d70, 0x10155d10, 0x10156440). When sleep
actually suspends the invocation, the scheduled frame copy retains both values;
teardown of the original releases its copies, and resumption keeps the copied
values (0x10149753, 0x101771f0, 0x101552b0, 0x10155090, 0x101640c0).
The seven `cacheroots` comparisons cover retention after the source local is
cleared, replacement, cached list keys, sleep/resume, and reentrant Del during
replacement before the final field read/write. Assignment operands stay owned
while that replacement runs user code.

Native call dispatch retains copied callback arguments (0x10132490). A resolved
DM proc frame retains its receiver and usr as well (0x10156890). The hardcoded
builtin dispatch path does not by itself establish an extra receiver retain
(0x10132550, 0x10137180). Explicit deletion remains distinct from dropping the
last ordinary reference.

## Reviewed instruction behavior

The named slots below identify the source operand retained by the native
interpreter; they do not imply that a result pushed on the stack is that slot.
Only the stated paths have been reviewed.

| Instructions | Reviewed scratch behavior |
| --- | --- |
| End 0x000; Ret 0x012 | Ret transfers its popped result into the frame return slot. Both exit through a tail that tears down the frame, clears A then B, and then delivers the result or callback (0x10153657, 0x1014a249). |
| New 0x001 | The handler uses stack slots for the type/result and arguments, without directly changing A or B, including across constructor dispatch (0x1014c0e4, 0x10167940). |
| STEP 0x086, STEP_RAND 0x08a | Move the popped mover into A. STEP with a vector direction first moves that vector into B. |
| STEP_TO 0x087, STEP_AWAY 0x088, STEP_TOWARDS 0x089 | Move the target into A, then the mover into B, before calling movement. |
| GetVar 0x033 | Resolve into A, transfer the resolved value onto the stack, then empty A. Resolution can itself update the frame cache. |
| SetVar 0x034 | Move the popped value into A before assignment. Local, argument, global, cache, and cache-key destinations transfer A into the destination and empty A. An object field write can leave A live. A chained field target first resolves its receiver into A, transfers that receiver into the frame cache, then restores the assignment value to A. |
| SetVarExpr 0x035 | Copy the top stack value into A, retaining both copies, before assignment. |
| Comparisons 0x037–0x03c | Move the popped right operand into A before comparing or calling an overload; the left operand initially stays on the stack. |
| Add, Sub, Mul, Div 0x03e–0x041 | Move the popped right operand into B. Some type-dependent paths also write A. |
| Mod 0x042 | On the reviewed binary path, move the right operand into B and then the left into A. Other branches require review. |
| Augmented shifts 0x04d–0x04e | Resolve the target into A. The numeric path converts the right operand without moving it into B, then replaces A with the numeric result. The overload path moves the right operand into B and later replaces A with the returned value. |
| Output 0x003 | Move the output value into A, then the target into B. |
| Legacy sound output 0x006 | Convert the repeat operand, then move the file into A and the target into B. |
| Stat 0x005; Link 0x007; Run 0x009; Key 0x00a | Move the value, URL, or file into A, then the name or target into B. |
| FTP output 0x008 | Move the name into A and file into B; the target is held separately through the call and then released. |
| Missile 0x00b | Move the end location into B and start location into A; the type operand is held separately through the operation and then released. |
| Del 0x00c | Move the popped operand into A, clear B, and then clear A before dispatching deletion. If releasing the sole counted reference initiates deletion, the reviewed path does not dispatch it again (0x1014c144, 0x10207190). |
| Test 0x00d | Move the popped operand into A before the operation. |
| Not 0x00e; Jmp/Jnz/Jz 0x00f–0x011 | The reviewed ordinary paths do not overwrite A or B. |
| EmptyList 0x019; NewList 0x01a; NewListTarget 0x058 | The reviewed handler bodies do not overwrite A or B (0x10148379, 0x10148315, 0x10148339). |
| IsLoc, IsMob, IsObj, IsArea, IsTurf 0x013–0x017 | Move the popped value into A before testing it; the test result is stored separately. |
| Path call 0x02b | Move the proc selector into A; a text selector is replaced by its resolved proc value. |
| Parent, self and global calls 0x02c–0x030 | Their ordinary call bodies do not visibly overwrite A or B. Their shared invocation-exit tail clears both. |
| NotFlag 0x04f; PushInt 0x050; Pop 0x051 | The reviewed ordinary paths do not overwrite A or B. Pop releases its stack value directly. |
| LocateRef 0x05b | Resolve and replace the top stack value without overwriting A or B (0x1014a382). |
| LocateType 0x097 | Transfer the popped container into A, releasing the previous A before the lookup; the type/query stays on the stack and is replaced by the result. B is unchanged (0x1014a39e). |
| Throw 0x12d | Transfer the popped exception into A, releasing the old A; then transfer the exception out of A to exception handling, leaving A empty. The handler does not write B (0x10150139). |
| RefCount 0x178 | Read the top stack value without writing A or B; replace that stack value with the native reference count less its own argument reference (or zero when the native count is zero). |

For chained GetVar targets, receiver resolution similarly transfers the
receiver into the frame cache before resolving the final value. This cache can
keep the receiver alive after its original local or argument is cleared.
The pending `steproots` fixture exercises these paths and checks the count
observed in a movement callback.

SetVar destination ownership, as reviewed in 0x1012fef0:

| Destination | Assignment value in A |
| --- | --- |
| usr, src, dot, cache, argument, local, global, cache key | Transferred into the destination; the previous destination is released before A is emptied. |
| Ordinary field, cache index | Passed to the write helper and left in A. |
| Chained target | Temporarily held while the receiver is resolved through A and transferred to cache; restored to A before the next destination is processed. |
| Pointer dereference | Temporarily held while the pointer is resolved into A; the temporary is released after the pointer-target write, leaving the resolved pointer in A. |
| args, world, null and other read-only modes | Report a write to a read-only variable; the helper does not consume A before reporting the error. |

Procedure selectors without dedicated assignment cases fall through to the
generic field-write helper; this observation does not establish that the write
succeeds. The exact scratch behavior when an error is caught remains open.

The default tile Enter/Exit contents loop uses a live chain iterator, not an
owning snapshot of all future participants (0x10184e70, 0x10185270, 0x10163f20,
0x1015ec30). This does not describe pixel movement's separate touch-set path.

## Datum destruction boundary

Automatic datum release dispatches Del with a persistent raw-count bias
`0x70000000` (release `0x101f7040`, retain `0x101f70f0`). An override that omits
its parent leaves the datum's field storage intact. Default Del dispatch
`0x10137180` reaches deallocation `0x101f74b0`, which clears those owning fields
through `0x101fc8e0`. Ordinary later retains/releases preserve the bias and do
not automatically dispatch Del again. The native count getter `0x10224340`
exposes the bias; the opcode converts the answer to float32.

Explicit datum deletion uses `0x101f8990`. It may dispatch again when other
references exist; a sole-reference operand release takes the automatic path
and avoids a second dispatch. The compiler can clear a deleted local before
the opcode, so a null local alone does not demonstrate global reference erasure.
`delownership` tests the retained field, repeated release, explicit parent
cleanup, count bias and direct Del invocation. These findings do not establish
the corresponding atom/client or sleeping-Del lifecycle rules.

## Remaining audit

This table is incomplete. A conservative syntactic scan of exported opcode
handler slices identified 176 candidate opcode values; shared tails inflate
that count, while indirect assignments can add writers the scan misses. Each
handler and its conditional helper paths still require review, especially
variable address modes, overloaded operators, iteration and call variants.
Exception-unwind and caught-error scratch cleanup also require further review;
the Throw handler alone does not establish their complete behavior.
Do not treat the table or candidate count as a complete implementation spec.
The full Interp_RunProc export at 0x1013dd30 is disassembly because whole-function
decompilation failed; the existing per-handler exports provide the reviewed
behavior above.
