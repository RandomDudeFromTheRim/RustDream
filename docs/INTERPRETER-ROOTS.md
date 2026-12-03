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

An immediate `spawn(-1)` clones the execution context and runs the child before
the parent resumes (0x101497f2, 0x101775d0). The child owns independent copies
of frame values including locals, args, src, usr, and cache values; the parent
remains live on the caller chain (0x10155090, 0x101640c0). The child invocation
has fresh scratch values. Its ordinary return clears its frame and scratch
before the parent continues; a sleeping child retains the scheduled frame copy
but not invocation scratch. A flag on the immediate child also stops caller
try-handler lookup at the spawn boundary (0x101336e0). `errorroots` T6 now checks
child errors and independent parent-local lifetime against live DD.

## Reviewed instruction behavior

The named slots below identify the source operand retained by the native
interpreter; they do not imply that a result pushed on the stack is that slot.
Only the stated paths have been reviewed.

| Instructions | Reviewed scratch behavior |
| --- | --- |
| End 0x000; Ret 0x012 | Ret transfers its popped result into the frame return slot. Both exit through a tail that tears down the frame, clears A then B, and then delivers the result or callback (0x10153657, 0x1014a249). |
| New 0x001 | The handler uses stack slots for the type/result and arguments, without directly changing A or B (0x1014c0e4, 0x10167940). Datum and object allocators hold an initial reference while type initializers run, before publishing the new instance into the caller's result slot (0x1020fdc0, 0x10210530, 0x10206b60). Argument slots retain their counted values during initialization despite being above the caller's reduced stack depth; constructor dispatch takes over those references without a copy retain (0x10156890, 0x1022a740). The result slot is populated before constructor dispatch. |
| STEP 0x086, STEP_RAND 0x08a | Move the popped mover into A. STEP with a vector direction first moves that vector into B. |
| STEP_TO 0x087, STEP_AWAY 0x088, STEP_TOWARDS 0x089 | Move the target into A, then the mover into B, before calling movement. |
| GetVar 0x033 | Resolve into A, transfer the resolved value onto the stack, then empty A. Resolution can itself update the frame cache. |
| SetVar 0x034 | Move the popped value into A before assignment. Local, argument, global, cache, and cache-key destinations transfer A into the destination and empty A. An object field write can leave A live. A chained field target first resolves its receiver into A, transfers that receiver into the frame cache, then restores the assignment value to A. |
| SetVarExpr 0x035 | Copy the top stack value into A, retaining both copies, before assignment. |
| Comparisons 0x037–0x03c | Move the popped right operand into A before comparing or calling an overload; the left operand initially stays on the stack. |
| Add, Sub, Mul, Div 0x03e–0x041 | Move the popped right operand into B. Ordinary numeric paths leave A unchanged; overload paths move the left operand into A and push the returned value separately, leaving both operand slots retained. Add/Sub have vector conversion paths that also replace A (0x1013fcca, 0x10140309, 0x10140839, 0x10140bdc). Other specialized branches require review. |
| Mod 0x042; Pow 0x06a | Overload paths move right into B, left into A, and push the result separately. Ordinary numeric paths leave A and B unchanged. Mod pixloc/vector paths move right into B but leave A unchanged (0x10141179, 0x101429e4). |
| AugAdd, AugSub, AugMul, AugDiv 0x045–0x048; AugBand, AugBor, AugXor 0x04a–0x04c | Resolve the target into A, then move the popped right operand into B before type dispatch (0x10143905, 0x10143e4f, 0x101441f2, 0x101444d7, 0x10144e2c, 0x101450c5, 0x10145373). AugAdd with a null target transfers B into A and empties B. The ordinary non-null list Add/Sub paths mutate the list and continue with both slots retained; other subsequent paths depend on type and destination. |
| AugMod 0x049, 0x177 | Resolve the target into A. The ordinary numeric path converts the right operand without writing B; overload and pixloc/vector paths move it into B (0x10144982, 0x10144c08). |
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
succeeds.

For a runtime error or throw caught by a handler in the current frame,
0x10153496 first releases stack values above the saved try depth, then clears
A and transfers the exception to the operand stack through A, leaving A empty.
It does not overwrite B. The Throw handler already transfers its exception out
of A before entering this catch. Later catch-block instructions may write either
slot. If there is no handler in the current frame but an eligible caller has
one, the exception is staged for propagation and the current frame exits first:
frame contents are cleared, then A and B, then the instance and its src/args
are released before the caller handles the exception (0x10153496, 0x101336e0,
0x10153657, 0x10158980). If no caller handler applies and world.Error is
invoked, it runs before this cleanup, while the failing frame and its A/B remain
live. Its exception argument is copied and retained for the call (0x10153496,
0x101567c0). Conditional rethrows and scheduling boundaries need separate
focused comparisons.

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
Eight `errorroots` checks cover ordinary world.Error delivery, argument/cache/B
ownership, outer operand prefixes, usr, immediate spawn and the exception holder.
Conditional rethrows and other scheduling boundaries remain incompletely covered;
the reviewed cleanup paths and writer inventory are not exhaustive.
Do not treat the table or candidate count as a complete implementation spec.
The full Interp_RunProc export at 0x1013dd30 is disassembly because whole-function
decompilation failed; the existing per-handler exports provide the reviewed
behavior above.

## Indexed operands and synchronous release (2026-12-03)

Native ListGet (0x10152c58) transfers the index to B, leaves A unchanged,
and keeps the receiver on the operand stack until the retained result replaces
it. ListSet (0x10152cbe) transfers the index to B and receiver to A. Its
separately owned RHS C survives reentrant setter calls and is released on normal
return. These are owning Values, not the frame's member cache.

For an out-of-bounds ordinary-list write, the setter throws before C's normal
release. The interpreter catch (0x10153496) and frame cleanup
(0x101589c0/0x1022a690) clear only registered active slots; C was already popped.
It remains retained after the failing proc returns. Null indexed writes take
the same unwind path; numeric indices raise
`cannot write to indexed value in this type of list`, other indices
`bad index`. Failed writes must report world.Error while C is still owned.
The runtime records these native retained Values separately; explicit deletion
invalidates their records. This is native parity, not a reclamation optimization.

Pop releases its operand before the next instruction. Proc-exit release likewise
precedes the caller's next instruction, including above 200,000 slots. The normal
exit-settle threshold is now 1; larger diagnostic overrides delay observable Del
side effects.

Native ordinary-list destruction (0x101f81b0/0x1010d0a0) removes the list identity
before callbacks, releases association values in descending native-key order,
then vector entries in reverse order. Child releases complete before the next
sibling. The runtime detaches payloads without dropping their retained edges
early, then drains an iterative release stack. Nested Del callbacks cannot drain
the outer destructor's unreleased siblings.

Ordinary association tree keys borrow the vector entry; they do not add another
reference. Alist insertion retains its own key. BYOND 516 alist destruction
(0x101f82e0) releases values without releasing keys, while full Cut and key
removal release both. These retained keys are explicitly accounted for rather
than conflated with a queued release.
