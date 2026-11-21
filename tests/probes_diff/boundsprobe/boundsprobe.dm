// bounds(), obounds() and bounds_dist() in pixels, with default 32x32 bounds and
// step_x/bound_x offsets, against dd.exe. dd.exe runs every check in one world, so
// each check deletes what it created.
/world
	maxx = 6
	maxy = 6
	maxz = 1

/turf/bp
/obj/bp
/mob/bp

/proc/names(list/L)
	var/list/out = list()
	for (var/atom/A in L)
		out += "[A.type]@[A.x],[A.y]"
	return out.Join(";")

/proc/t1()
	var/turf/T = locate(3, 3, 1)
	return "[names(bounds(T))]/[length(bounds(T, 1))]/[names(obounds(T))]"

/proc/t2()
	var/obj/bp/O = new(locate(3, 3, 1))
	. = "[names(bounds(O))]/[names(obounds(O))]"
	del(O)

/proc/t3()
	var/obj/bp/O = new(locate(3, 3, 1))
	var/mob/bp/M = new(locate(4, 3, 1))
	. = "[names(bounds(O, 32, 0))]/[names(obounds(O, 1))]"
	del(O)
	del(M)

/proc/t4()
	var/obj/bp/O = new(locate(3, 3, 1))
	. = "[length(bounds(O, -12, -12, 24, 24))]|[length(bounds(O, 12))]|[length(bounds(O, 0, 0, 1, 0))]|[length(bounds(O, 0, 0, 0, 1))]"
	del(O)

/proc/t5()
	return "[names(bounds(33, 33, 32, 32, 1))]/[length(bounds(1, 1, 64, 32, 1))]/[length(bounds(1, 1, 65, 32, 1))]"

/proc/t6()
	var/turf/A = locate(2, 2, 1)
	var/turf/B = locate(3, 2, 1)
	var/turf/C = locate(5, 2, 1)
	var/turf/D = locate(4, 4, 1)
	return "[bounds_dist(A, A)]|[bounds_dist(A, B)]|[bounds_dist(A, C)]|[bounds_dist(A, D)]"

/proc/t7()
	var/obj/bp/O = new(locate(2, 2, 1))
	var/obj/bp/P = new(locate(3, 2, 1))
	P.step_x = 10
	var/obj/bp/Q = new(locate(2, 2, 1))
	Q.bound_x = 8
	Q.bound_width = 16
	. = "[bounds_dist(O, P)]|[bounds_dist(O, Q)]|[bounds_dist(P, Q)]|[names(bounds(P))]|[names(bounds(Q))]"
	del(O)
	del(P)
	del(Q)

/proc/t8()
	var/obj/bp/O = new
	try
		. = "[length(bounds(O))]"
	catch(var/exception/e)
		. = "err=[e.name]"
	del(O)

/proc/t9()
	var/obj/bp/O = new(locate(6, 6, 1))
	var/mob/bp/M = new(locate(5, 5, 1))
	. = "[names(bounds(O, 1))]"
	del(O)
	del(M)

/proc/t10()
	var/obj/bp/O = new(locate(3, 3, 1))
	. = "[length(obounds(O, 0))]|[length(obounds(O, 2))]|[length(obounds(O, 0, 0, 2, 0))]|[length(obounds(O, 40, 0))]|[length(bounds(O, 0))]"
	del(O)

/proc/t11()
	var/obj/bp/O = new(locate(3, 3, 1))
	var/obj/bp/P = new(O)
	try
		. = "[length(bounds(P))]"
	catch(var/exception/e)
		. = "err=[e.name]"
	. += "|[bounds_dist(O, locate(3, 3, 1))]"
	del(O)

/world/New()
	var/out = ""
	for (var/i in 1 to 11)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_boundsprobe.txt")
