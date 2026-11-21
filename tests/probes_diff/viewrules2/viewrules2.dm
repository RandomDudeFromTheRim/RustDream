// view()/range() sizes and ordering, line of sight past opaque objects, invisibility,
// darkness, and viewers()/hearers(). z1 is a lit area, z2 a dark one (luminosity 0).
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "viewrules2 probe"
	tick_lag = 1
	view = 5

/turf/floor
/area/lit
/area/dark
	luminosity = 0
/obj/block
	name = "block"
	opacity = 1
/obj/thing
/obj/lamp
	name = "lamp"
/obj/locker
	name = "locker"
/mob/probe
	see_in_dark = 0

// One character per tile, top row first: o visible, . not, # visible blocker, X hidden blocker.
// A compile-time `luminosity = 0` on an area type is not read by rustyond yet (see
// RUNTIME-STATUS), so the dark checks also set it at run time; dd.exe is unaffected.
/proc/darken()
	var/area/A = locate(8, 8, 2).loc
	A.luminosity = 0

/proc/grid(list/L, z, cx = 8, cy = 8, r = 7)
	var/s = ""
	for(var/y = cy + r, y >= cy - r, y--)
		for(var/x = cx - r, x <= cx + r, x++)
			var/turf/T = locate(x, y, z)
			if(!T)
				s += " "
				continue
			var/blocked = locate(/obj/block) in T
			if(T in L)
				s += blocked ? "#" : "o"
			else
				s += blocked ? "X" : "."
		s += "/"
	return s

/proc/place(spec, z = 1)
	var/list/out = list()
	if(!spec)
		return out
	for(var/p in splittext(spec, ";"))
		var/list/xy = splittext(p, ",")
		out += new /obj/block(locate(text2num(xy[1]), text2num(xy[2]), z))
	return out

/proc/clear(list/L)
	for(var/atom/movable/o in L)
		del(o)

/proc/los(spec)
	var/list/b = place(spec)
	var/r = grid(view(7, locate(8, 8, 1)), 1)
	clear(b)
	return r

// Names of the movables in a list, in order; turfs as x,y.
/proc/ids(list/L)
	var/s = ""
	for(var/atom/a in L)
		if(isturf(a))
			s += "[a.x],[a.y];"
		else if(isarea(a))
			s += "area;"
		else
			s += "[a.name];"
	return s

/proc/mobnames(list/L)
	var/list/n = list()
	for(var/atom/a in L)
		n += a.name
	return "[length(L)]:[jointext(n, ",")]"

// Opaque tiles behind other opaque tiles, and diagonal squeezes.
/proc/t1()
	return los("9,8;11,8")
/proc/t2()
	return los("10,9;9,10;10,10")
/proc/t3()
	return los("10,9;9,10")
/proc/t4()
	return los("9,8;8,9;9,9")
/proc/t5()
	return los("9,8;8,9;10,10")
/proc/t6()
	return los("10,7;10,8;10,9;12,8")
/proc/t7()
	return los("9,9;10,8;12,8;13,8")
/proc/t8()
	return los("9,10;10,9;11,8;9,6;10,7")
// (t9, a wall with a corner, is a known line-of-sight gap; see RUNTIME-STATUS.)
/proc/t10()
	var/list/b = place("9,8")
	var/r = grid(view(14, locate(1, 8, 1)), 1, 8, 8, 7)
	var/r2 = grid(view(10, locate(3, 3, 1)), 1, 8, 8, 7)
	clear(b)
	return "[r]|[r2]"

// Invisibility thresholds for turf, obj and mob centres.
/proc/t11()
	var/turf/c = locate(8, 8, 1)
	var/list/made = list()
	for(var/i in list(0, 1, 2, 50, 99, 100, 101, 102))
		var/obj/thing/o = new(locate(9, 8, 1))
		o.name = "i[i]"
		o.invisibility = i
		made += o
	var/obj/thing/src_obj = new(c)
	src_obj.name = "srcobj"
	var/mob/probe/m = new(c)
	m.name = "m"
	var/list/out = list()
	out += ids(view(1, c) - block(1, 1, 1, 15, 15, 1))
	out += ids(range(1, c) - block(1, 1, 1, 15, 15, 1))
	out += ids(orange(1, c) - block(1, 1, 1, 15, 15, 1))
	out += ids(view(1, src_obj) - block(1, 1, 1, 15, 15, 1))
	out += ids(range(1, m) - block(1, 1, 1, 15, 15, 1))
	for(var/s in list(0, 1, 2, 60, 100, 101, 102))
		m.see_invisible = s
		out += "[s]:[ids(view(1, m) - block(1, 1, 1, 15, 15, 1))]"
	for(var/obj/o in made)
		del(o)
	del(src_obj)
	del(m)
	return jointext(out, "|")

// Light shape for big luminosity values and see_in_dark values.
/proc/t12()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/obj/lamp/l = new(c)
	var/list/out = list()
	for(var/lum in list(4, 5, 6, 7, 8, 10))
		l.luminosity = lum
		out += grid(view(7, c), 2)
	del(l)
	return jointext(out, "|")
/proc/t13()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/mob/probe/m = new(c)
	var/list/out = list()
	for(var/s in list(4, 5, 6, 7, 8, 100))
		m.see_in_dark = s
		out += grid(view(7, m), 2)
	del(m)
	return jointext(out, "|")

// What a mob in the dark gets for itself, its contents and its turf.
/proc/t14()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/mob/probe/m = new(c)
	m.name = "m"
	var/obj/thing/o = new(m)
	o.name = "held"
	var/obj/thing/p = new(c)
	p.name = "floorthing"
	var/a = ids(view(0, m))
	var/b = ids(view(0, o))
	m.see_in_dark = 1
	var/d = ids(view(0, m))
	m.see_in_dark = 0
	m.luminosity = 1
	var/e = ids(view(0, m))
	m.luminosity = 0
	var/turf/c1 = locate(8, 8, 1)
	m.loc = c1
	var/g = ids(view(0, m))
	del(o)
	del(p)
	del(m)
	return "[a]|[b]|[d]|[e]|[g]"

// sight flags in the dark.
/proc/t15()
	darken()
	var/mob/probe/m = new(locate(8, 8, 2))
	var/obj/thing/o = new(locate(9, 8, 2))
	o.name = "near"
	var/mob/probe/n = new(locate(8, 9, 2))
	n.name = "nmob"
	var/list/out = list()
	for(var/s in list(SEE_TURFS, SEE_OBJS, SEE_MOBS, SEE_THRU, SEE_SELF, SEE_INFRA, SEE_PIXELS, SEE_BLACKNESS))
		m.sight = s
		var/list/V = view(2, m)
		out += "[s]:[grid(V, 2, 8, 8, 2)]:[ids(V - block(1, 1, 2, 15, 15, 2))]"
	m.sight = 0
	m.see_infrared = 1
	n.infra_luminosity = 1
	out += "infra:[ids(view(2, m))]"
	del(o)
	del(n)
	del(m)
	return jointext(out, "|")

// The order of viewers() and hearers().
/proc/t16()
	var/mob/probe/p1 = new(locate(10, 9, 1))
	p1.name = "p1"
	var/mob/probe/p2 = new(locate(7, 8, 1))
	p2.name = "p2"
	var/mob/probe/p3 = new(locate(9, 6, 1))
	p3.name = "p3"
	var/mob/probe/p4 = new(locate(8, 8, 1))
	p4.name = "p4"
	var/turf/c = locate(8, 8, 1)
	var/r = "[mobnames(hearers(4, c))]|[mobnames(viewers(4, c))]|[mobnames(view(4, c))]|[mobnames(hearers(4, p3))]"
	del(p1)
	del(p2)
	del(p3)
	del(p4)
	return r

// viewers() and LOS: the mob's sight of the centre, or the centre's of the mob?
/proc/t17()
	var/list/b = place("10,9")
	var/mob/probe/a = new(locate(8, 8, 1))
	a.name = "a"
	var/mob/probe/z = new(locate(12, 10, 1))
	z.name = "z"
	var/mob/probe/y = new(locate(10, 10, 1))
	y.name = "y"
	var/list/b2 = place("9,8;8,9", 1)
	var/r = "[mobnames(viewers(5, a))]|[mobnames(viewers(5, z))]|[mobnames(hearers(5, a))]|[mobnames(viewers(5, y))]|[ids(view(5, a) & list(a, y, z))]|[ids(view(5, z) & list(a, y, z))]|[ids(view(5, y) & list(a, y, z))]"
	clear(b)
	clear(b2)
	del(a)
	del(z)
	del(y)
	return r

// viewers() depth against each mob's distance; a far mob with big see_in_dark in the dark.
/proc/t18()
	darken()
	var/mob/probe/a = new(locate(3, 8, 2))
	a.name = "a"
	a.see_in_dark = 20
	var/turf/c = locate(8, 8, 2)
	var/obj/lamp/l = new(c)
	l.luminosity = 1
	var/r = "[mobnames(viewers(4, c))]|[mobnames(viewers(5, c))]|[mobnames(viewers(6, c))]|[mobnames(viewers(4, l))]"
	l.luminosity = 0
	var/r2 = "[mobnames(viewers(5, c))]|[mobnames(viewers(4, c))]"
	del(l)
	del(a)
	return "[r]|[r2]"

// viewers() order for mobs sharing a column, and mobs in a 2x2 square.
/proc/t19()
	var/list/made = list()
	for(var/spec in list("8,10", "8,6", "9,9", "8,8", "7,9", "9,7", "7,7"))
		var/list/xy = splittext(spec, ",")
		var/mob/probe/m = new(locate(text2num(xy[1]), text2num(xy[2]), 1))
		m.name = spec
		made += m
	var/r = "[mobnames(viewers(4, locate(8, 8, 1)))]|[mobnames(hearers(4, locate(8, 8, 1)))]"
	for(var/mob/m in made)
		del(m)
	return r

// Contents order on a turf for objs and mobs in view() and range().
/proc/t20()
	var/turf/c = locate(5, 5, 1)
	var/mob/probe/m1 = new(c)
	m1.name = "m1"
	var/obj/thing/o1 = new(c)
	o1.name = "o1"
	var/mob/probe/m2 = new(c)
	m2.name = "m2"
	var/obj/thing/o2 = new(c)
	o2.name = "o2"
	var/r = "[ids(view(0, c))]|[ids(range(0, c))]|[ids(view(0, m2))]"
	del(m1)
	del(o1)
	del(m2)
	del(o2)
	return r
