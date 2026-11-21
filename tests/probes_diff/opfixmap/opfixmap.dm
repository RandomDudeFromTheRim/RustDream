// opcode audit quick fixes that need turfs: viewers loops, in turf/area
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "opfixmap probe"
	tick_lag = 1

/turf/floor
/area/test
/area/other
/mob/watcher
/obj/thing

/proc/names(list/L)
	var/list/out = list()
	for (var/atom/a in L)
		out += a.name
	return jointext(sortList(out), ",")

/proc/sortList(list/L)
	var/list/out = L.Copy()
	for (var/i in 1 to out.len)
		for (var/j in 1 to out.len - i)
			if (sorttext(out[j], out[j + 1]) < 0)
				out.Swap(j, j + 1)
	return out

// dd.exe runs every check in one world, so each check builds its own mobs.
var/global/made = 0
/proc/setup()
	made++
	var/mob/watcher/a = new(locate(3, 3, 1))
	a.name = "a[made]"
	var/mob/watcher/b = new(locate(4, 3, 1))
	b.name = "b[made]"
	var/mob/watcher/c = new(locate(7, 7, 1))
	c.name = "c[made]"
	return a

/proc/loopnames(kind, center)
	var/list/out = list()
	switch (kind)
		if (1)
			for (var/mob/m in viewers(2, center))
				out += m.name
		if (2)
			for (var/mob/m in oviewers(2, center))
				out += m.name
		if (3)
			for (var/mob/m in hearers(2, center))
				out += m.name
		if (4)
			for (var/mob/m in ohearers(2, center))
				out += m.name
	return jointext(sortList(out), ",")

// for (m in viewers(...)) iterates the same set the viewers() list holds.
/proc/t1()
	var/mob/a = setup()
	return "[loopnames(1, a) == names(viewers(2, a))],[loopnames(2, a) == names(oviewers(2, a))],[loopnames(3, a) == names(hearers(2, a))],[loopnames(4, a) == names(ohearers(2, a))],[length(loopnames(1, a)) > 0]"

/proc/t3()
	var/turf/T = locate(2, 2, 1)
	var/turf/U = locate(6, 6, 1)
	var/obj/thing/o = new(T)
	var/obj/thing/inner = new(o)
	var/area/A = T.loc
	var/area/B = U.loc
	return "[o in T],[o in U],[inner in T],[o in A],[T in A],[T in B],[U in B],[o in world],[T in world],[A in world],[inner in o]"

/proc/t4()
	var/turf/T = locate(1, 6, 1)
	var/obj/thing/o = new(T)
	var/mob/watcher/m = new(T)
	var/out = ""
	for (var/k, v in T)
		out += "[istype(k, /obj) ? "obj" : (istype(k, /mob) ? "mob" : "?")]=[isnull(v) ? "null" : v];"
	return "[out]|[o in T],[m in T]"
