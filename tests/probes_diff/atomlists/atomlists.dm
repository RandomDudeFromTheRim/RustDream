// contents, vis_contents, vis_locs and locs as special lists.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "atomlists probe"
	tick_lag = 1
	maxx = 4
	maxy = 4
	maxz = 1

/obj/box
/obj/thing
	var/entered = 0
	var/exited = 0
/obj/box/Entered(atom/movable/A, atom/old)
	world.log << "entered [A] from [old]"
/mob/probe

/proc/where(atom/movable/A)
	if (isnull(A.loc))
		return "null"
	if (isturf(A.loc))
		return "[A.x],[A.y]"
	return "[A.loc.name]"

// contents += moves an atom in; -= moves it out.
// (dd.exe's contents list is also live: a saved `L = B.contents` follows later
// moves and `L == B.contents` holds. rustyond reads a snapshot; RUNTIME-STATUS
// lists it as a known gap, so it is not checked here.)
/proc/t1()
	var/list/out = list()
	var/obj/box/B = new(locate(1, 1, 1))
	B.name = "box"
	var/obj/thing/T = new(locate(2, 2, 1))
	T.name = "thing"
	B.contents += T
	out += "in=[where(T)]|len=[length(B.contents)]"
	B.contents -= T
	out += "out=[where(T)]|len=[length(B.contents)]"
	return jointext(out, "|")

// contents = list() replaces.
/proc/t2()
	var/list/out = list()
	var/obj/box/B = new(locate(1, 1, 1))
	B.name = "box"
	var/obj/thing/T1 = new(B)
	T1.name = "t1"
	var/obj/thing/T2 = new(locate(3, 3, 1))
	T2.name = "t2"
	B.contents = list(T2)
	out += "t1=[where(T1)]|t2=[where(T2)]|len=[length(B.contents)]"
	return jointext(out, "|")

// turf and mob contents.
/proc/t3()
	var/list/out = list()
	var/turf/A = locate(1, 2, 1)
	var/mob/probe/M = new(locate(4, 4, 1))
	M.name = "probe"
	var/obj/thing/T = new
	T.name = "thing"
	A.contents += T
	out += "turf=[where(T)]"
	M.contents += T
	out += "mob=[where(T)]|mlen=[length(M.contents)]"
	M.contents -= T
	out += "removed=[where(T)]"
	return jointext(out, "|")

// contents += a non-atom, a list.
/proc/t4()
	var/list/out = list()
	var/obj/box/B = new
	var/obj/thing/T1 = new
	var/obj/thing/T2 = new
	B.contents += list(T1, T2)
	out += "listadd=[length(B.contents)]|t1in=[T1.loc == B]"
	try
		B.contents += 5
		out += "num=ok"
	catch (var/exception/e)
		out += "num=[e.name]"
	try
		B.contents += "x"
		out += "text=ok"
	catch (var/exception/e2)
		out += "text=[e2.name]"
	out += "len=[length(B.contents)]"
	return jointext(out, "|")

// vis_contents: a real list per atom, vis_locs its inverse.
/proc/t5()
	var/list/out = list()
	var/obj/box/A = new(locate(1, 1, 1))
	var/obj/box/C = new(locate(2, 1, 1))
	var/obj/thing/T = new
	A.vis_contents += T
	C.vis_contents += T
	out += "a=[length(A.vis_contents)]|c=[length(C.vis_contents)]|locs=[length(T.vis_locs)]"
	out += "first=[T.vis_locs[1] == A]"
	A.vis_contents -= T
	out += "after=[length(T.vis_locs)]"
	A.vis_contents += T
	T.vis_locs = null
	out += "cleared=[length(A.vis_contents)],[length(C.vis_contents)],[length(T.vis_locs)]"
	var/list/L = list(T)
	A.vis_contents = L
	L += new /obj/thing
	out += "copy=[length(A.vis_contents)]|same=[A.vis_contents == L]"
	A.vis_contents = null
	out += "nulled=[islist(A.vis_contents)]:[length(A.vis_contents)]"
	A.vis_contents += T
	A.vis_contents += T
	out += "dup=[length(A.vis_contents)]"
	return jointext(out, "|")

// vis_contents refuses non-atoms.
/proc/t6()
	var/list/out = list()
	var/obj/box/A = new
	try
		A.vis_contents += 5
		out += "num=ok"
	catch (var/exception/e)
		out += "num=[e.name]"
	try
		A.vis_contents += new /datum
		out += "datum=ok"
	catch (var/exception/e2)
		out += "datum=[e2.name]"
	out += "len=[length(A.vis_contents)]"
	return jointext(out, "|")

// locs
/proc/t7()
	var/list/out = list()
	var/obj/thing/T = new(locate(2, 2, 1))
	out += "onturf=[length(T.locs)]:[T.locs[1] == T.loc]"
	var/obj/thing/N = new
	out += "null=[islist(N.locs)]:[length(N.locs)]"
	var/obj/box/B = new(locate(1, 1, 1))
	var/obj/thing/I = new(B)
	out += "inbox=[islist(I.locs)]:[length(I.locs)]"
	var/obj/thing/W = new(locate(2, 2, 1))
	W.bound_width = 64
	out += "wide=[length(W.locs)]"
	W.bound_height = 64
	out += "big=[length(W.locs)]"
	W.step_x = 16
	out += "stepped=[length(W.locs)]"
	var/obj/thing/E = new(locate(4, 4, 1))
	E.bound_width = 64
	out += "edge=[length(E.locs)]"
	return jointext(out, "|")

// locs is a fresh snapshot.
/proc/t8()
	var/obj/thing/T = new(locate(2, 2, 1))
	var/list/L = T.locs
	T.loc = locate(3, 3, 1)
	return "old=[L[1] == locate(2, 2, 1)]|new=[T.locs[1] == locate(3, 3, 1)]|same=[L == T.locs]"

// contents = null, and contents of a new obj.
/proc/t9()
	var/obj/box/B = new
	var/obj/thing/T = new(B)
	var/list/out = list()
	try
		B.contents = null
		out += "null=ok"
	catch (var/exception/e)
		out += "null=[e.name]"
	out += "t=[isnull(T.loc) ? "null" : "box"]|len=[length(B.contents)]"
	return jointext(out, "|")

// mob group and client-less defaults.
/proc/t10()
	var/mob/M = new
	M.group += new /mob
	return "group=[length(M.group)]"
