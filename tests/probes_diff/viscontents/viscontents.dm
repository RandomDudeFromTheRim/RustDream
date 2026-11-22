// vis_contents / vis_locs / vis_flags: built-in special lists with dd.exe's semantics.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "viscontents probe"
	tick_lag = 1
	maxx = 5
	maxy = 5
	maxz = 1

/obj/v
/datum/d

/proc/refs(list/L)
	if (!L)
		return "null"
	var/list/out = list()
	for (var/x in L)
		if (isnull(x))
			out += "null"
		else if (isturf(x))
			var/turf/T = x
			out += "T[T.x],[T.y]"
		else if (istype(x, /atom))
			var/atom/A = x
			out += A.name
		else
			out += "[x]"
	return "[length(L)]:" + jointext(out, ",")

/proc/mk(name)
	var/obj/v/O = new(locate(1, 1, 1))
	O.name = name
	return O

// Defaults: empty lists on turf, obj and mob; vis_flags 0.
/proc/t1()
	var/obj/O = new
	var/mob/M = new
	var/turf/T = locate(1, 1, 1)
	return "o=[islist(O.vis_contents)],[length(O.vis_contents)],[islist(O.vis_locs)],[length(O.vis_locs)]|m=[islist(M.vis_contents)],[islist(M.vis_locs)]|t=[islist(T.vis_contents)],[islist(T.vis_locs)]|f=[O.vis_flags],[isnum(O.vis_flags)],[T.vis_flags]"

// Adding fills the other side's vis_locs; duplicates and self are ignored.
/proc/t2()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	A.vis_contents += B
	A.vis_contents += B
	A.vis_contents += A
	return "a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]|al=[refs(A.vis_locs)]"

// Removing updates vis_locs.
/proc/t3()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += list(B, C)
	var/r1 = refs(A.vis_contents)
	A.vis_contents -= B
	return "[r1]|a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]|cl=[refs(C.vis_locs)]"

// Non-atom values.
/proc/t4()
	var/obj/A = mk("a")
	var/list/out = list()
	for (var/v in list(5, "text", new /datum/d, /obj, locate(/area), image(null)))
		try
			A.vis_contents += v
			out += "ok[length(A.vis_contents)]"
		catch (var/exception/e)
			out += "E:[e.name]"
	return "[jointext(out, ";")]|a=[length(A.vis_contents)]"

// Assigning a list replaces the contents and fixes both sides.
/proc/t5()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += B
	A.vis_contents = list(C, C)
	return "a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]|cl=[refs(C.vis_locs)]"

// Assigning null or a non-list.
/proc/t6()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	A.vis_contents += B
	var/r = "ok"
	try
		A.vis_contents = null
	catch (var/exception/e)
		r = "E:[e.name]"
	var/r2 = "ok"
	try
		A.vis_contents = B
	catch (var/exception/e2)
		r2 = "E:[e2.name]"
	return "[r]|[r2]|a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]"

// vis_locs += adds the other way round.
/proc/t7()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	B.vis_locs += A
	var/r1 = "a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]"
	B.vis_locs -= A
	return "[r1]|a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]"

// Deleting a member drops it from the holder; deleting the holder empties vis_locs.
/proc/t8()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += list(B, C)
	del B
	var/r1 = refs(A.vis_contents)
	del A
	return "[r1]|cl=[refs(C.vis_locs)]"

// The list value is the same special list on every read.
/proc/t9()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/list/L = A.vis_contents
	L += B
	var/list/K = L.Copy()
	K += A
	return "a=[refs(A.vis_contents)]|same=[L == A.vis_contents]|k=[length(K)]|bl=[refs(B.vis_locs)]"

// Index writes, Cut, len, Insert, Remove.
/proc/t10()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	var/obj/D = mk("d")
	A.vis_contents += list(B, C)
	var/list/out = list()
	try
		A.vis_contents[1] = D
		out += "set:[refs(A.vis_contents)]:[refs(B.vis_locs)]:[refs(D.vis_locs)]"
	catch (var/exception/e)
		out += "set:E:[e.name]"
	try
		A.vis_contents.Cut(1, 2)
		out += "cut:[refs(A.vis_contents)]"
	catch (var/exception/e2)
		out += "cut:E:[e2.name]"
	try
		A.vis_contents.len = 0
		out += "len:[refs(A.vis_contents)]:[refs(C.vis_locs)]"
	catch (var/exception/e3)
		out += "len:E:[e3.name]"
	return jointext(out, "|")

/proc/t11()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	var/list/out = list()
	try
		A.vis_contents.Add(B)
		out += "add:[refs(A.vis_contents)]"
	catch (var/exception/e)
		out += "add:E:[e.name]"
	try
		A.vis_contents.Insert(1, C)
		out += "ins:[refs(A.vis_contents)]"
	catch (var/exception/e2)
		out += "ins:E:[e2.name]"
	try
		A.vis_contents.Remove(B)
		out += "rem:[refs(A.vis_contents)]:[refs(B.vis_locs)]"
	catch (var/exception/e3)
		out += "rem:E:[e3.name]"
	return jointext(out, "|")

// A cycle (B in A, then A in B).
/proc/t12()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += B
	B.vis_contents += C
	B.vis_contents += A
	C.vis_contents += A
	return "a=[refs(A.vis_contents)]|b=[refs(B.vis_contents)]|c=[refs(C.vis_contents)]"

// Turfs: in vis_contents and holding it.
/proc/t13()
	var/turf/T = locate(2, 2, 1)
	var/turf/U = locate(3, 3, 1)
	var/obj/A = mk("a")
	A.vis_contents += T
	T.vis_contents += A
	U.vis_contents += T
	T.vis_contents += U
	return "a=[refs(A.vis_contents)]|t=[refs(T.vis_contents)]|tl=[refs(T.vis_locs)]|u=[refs(U.vis_contents)]|ul=[refs(U.vis_locs)]"

// vis_locs order with several holders added out of creation order.
/proc/t14()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	var/obj/X = mk("x")
	C.vis_contents += X
	A.vis_contents += X
	B.vis_contents += X
	var/turf/T = locate(4, 4, 1)
	T.vis_contents += X
	return "xl=[refs(X.vis_locs)]"

// vis_flags reads and writes.
/proc/t15()
	var/obj/A = mk("a")
	A.vis_flags = VIS_INHERIT_ICON | VIS_HIDE
	var/r = "[A.vis_flags]"
	A.vis_flags = 70000
	r += ",[A.vis_flags]"
	A.vis_flags = 1.5
	r += ",[A.vis_flags]"
	A.vis_flags = -1
	r += ",[A.vis_flags]"
	return r

// Images hold vis_contents too.
/proc/t16()
	var/image/I = image(null)
	var/obj/B = mk("b")
	var/r = "[islist(I.vis_contents)]"
	I.vis_contents += B
	return "[r]|i=[length(I.vis_contents)]|bl=[length(B.vis_locs)]"

// vis_locs assignment.
/proc/t17()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/r = "ok"
	try
		B.vis_locs = list(A)
	catch (var/exception/e)
		r = "E:[e.name]"
	return "[r]|a=[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]"

// Mob/obj in the list, `in`, Find, and a copy with list().
/proc/t18()
	var/obj/A = mk("a")
	var/mob/M = new(locate(1, 1, 1))
	M.name = "m"
	A.vis_contents += M
	var/list/L = list() + A.vis_contents
	return "in=[(M in A.vis_contents)]|find=[A.vis_contents.Find(M)]|l=[refs(L)]|ml=[refs(M.vis_locs)]"

// vis_contents in vars. (`A.vis_contents.type` is /list on dd.exe; list `.type` is a
// general rustyond gap, docs/RUNTIME-STATUS.md.)
/proc/t19()
	var/obj/A = mk("a")
	return "v=[("vis_contents" in A.vars)],[("vis_locs" in A.vars)],[("vis_flags" in A.vars)]"

// Swap and a list holding non-atoms on assignment.
/proc/t20()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents = list(B, 5, "x", C)
	var/r = refs(A.vis_contents)
	A.vis_contents.Swap(1, 2)
	return "[r]|[refs(A.vis_contents)]"

// Removing what is not there, and -= a list.
/proc/t21()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += list(B, C)
	A.vis_contents -= 5
	A.vis_contents -= A
	var/r = refs(A.vis_contents)
	A.vis_contents -= list(B, C)
	return "[r]|[refs(A.vis_contents)]|[refs(B.vis_locs)]"

// A movable inside a turf's vis_contents, then the turf is replaced.
/proc/t22()
	var/turf/T = locate(5, 5, 1)
	var/obj/A = mk("a")
	T.vis_contents += A
	var/turf/N = new /turf(T)
	return "same=[N == T]|t=[refs(N.vis_contents)]|al=[refs(A.vis_locs)]"

// len growth and |= / &=.
/proc/t23()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents |= list(B, C)
	var/r = refs(A.vis_contents)
	A.vis_contents &= list(C)
	r += "|[refs(A.vis_contents)]|[refs(B.vis_locs)]"
	try
		A.vis_contents.len = 3
		r += "|len3:[refs(A.vis_contents)]"
	catch (var/exception/e)
		r += "|len3:E:[e.name]"
	return r

// Deleting the holder empties the item's vis_locs. (dd.exe also turns a kept reference
// to the deleted holder's vis_contents into null; rustyond keeps an empty list, see
// docs/RUNTIME-STATUS.md.)
/proc/t24()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	A.vis_contents += B
	del A
	return "bl=[refs(B.vis_locs)]"

// ^= on a vis_contents: a toggle, or a number?
/proc/t25()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += B
	var/r = ""
	try
		A.vis_contents ^= list(B, C)
		r = "l=[islist(A.vis_contents)]|[refs(A.vis_contents)]|bl=[refs(B.vis_locs)]|cl=[refs(C.vis_locs)]"
	catch (var/exception/e)
		r = "E:[e.name]|[refs(A.vis_contents)]"
	return r

// Swap on a vis_locs.
/proc/t26()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	A.vis_contents += C
	B.vis_contents += C
	var/r = refs(C.vis_locs)
	try
		C.vis_locs.Swap(1, 2)
		r += "|[refs(C.vis_locs)]"
	catch (var/exception/e)
		r += "|E:[e.name]"
	return r + "|a=[refs(A.vis_contents)]|b=[refs(B.vis_contents)]"

// A class default vis_contents holds only constants, which are not atoms.
/obj/vd
	vis_contents = list(/obj/v, 3, "x")

/proc/t27()
	var/obj/vd/D = new
	return "[islist(D.vis_contents)],[length(D.vis_contents)]"

// Swap on a vis_contents, then the order a later add sees.
/proc/t28()
	var/obj/A = mk("a")
	var/obj/B = mk("b")
	var/obj/C = mk("c")
	var/obj/D = mk("d")
	A.vis_contents += list(B, C)
	A.vis_contents.Swap(1, 2)
	A.vis_contents += D
	A.vis_contents.Swap(1, 3)
	return refs(A.vis_contents)
