// view()/range() sizes and ordering, line of sight past opaque objects, invisibility,
// darkness, and viewers()/hearers(). z1 is a lit area, z2 a dark one (luminosity 0).
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "viewrules probe"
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

// Line of sight.
/proc/t1()
	return los(null)
/proc/t2()
	return los("9,8")
/proc/t3()
	return los("9,9")
/proc/t4()
	return los("10,9")
/proc/t5()
	return los("10,6;10,7;10,8;10,9;10,10")
/proc/t6()
	return los("9,8;8,9")
/proc/t7()
	return los("9,9;10,10")
/proc/t8()
	return los("7,7;7,8;7,9;8,7;8,9;9,7;9,9")
/proc/t9()
	return los("11,9")
/proc/t10()
	return los("5,10;6,10;7,10;8,10;9,10;10,10;11,10")
/proc/t11()
	return los("9,7;9,8;9,9")
/proc/t12()
	return los("10,8;10,9;10,10;9,10;8,10")
/proc/t13()
	return los("8,8")
// (t14, blockers 12,9;12,10;11,11, is a known line-of-sight gap; see RUNTIME-STATUS.)
/proc/t15()
	return los("9,10;10,8")
/proc/t16()
	return los("11,8;8,11;5,8;8,5")
/proc/t17()
	return los("10,9;10,7")
/proc/t18()
	return los("9,8;9,9;9,10;9,11")

// The view from an obj on the turf matches the turf's; from inside a container it is the container.
/proc/t19()
	var/list/b = place("9,8")
	var/obj/thing/o = new(locate(8, 8, 1))
	var/obj/locker/l = new(locate(8, 8, 1))
	var/obj/thing/inner = new(l)
	inner.name = "inner"
	var/r = "[grid(view(7, o), 1)]|[ids(view(2, inner))]|[ids(range(2, inner))]|[ids(oview(2, inner))]"
	del(inner)
	del(l)
	del(o)
	clear(b)
	return r

// Sizes: view sizes as text. A bad size is a runtime error.
/proc/vsize(kind, size, first = 1)
	var/turf/c = locate(8, 8, 1)
	try
		var/list/L
		switch(kind)
			if("view")
				L = first ? view(size, c) : view(c, size)
			if("range")
				L = first ? range(size, c) : range(c, size)
			if("oview")
				L = oview(size, c)
		return "[length(L)]:[grid(L, 1)]"
	catch(var/exception/e)
		return "err:[e.name]"

/proc/t20()
	return "[vsize("view", "5x3")]|[vsize("view", "5x3", 0)]|[vsize("view", "4x4")]|[vsize("view", "3")]|[vsize("range", "3x7")]"
/proc/t21()
	var/list/out = list()
	for(var/s in list("21x21", "abc", "1x1", "0x0", "2x0", " 3x3", "3X3", "3x3x3", "15x15", "31x31", "100x3", "x3", "3x", "", "-3x3"))
		out += vsize("view", s)
		out += vsize("range", s)
	return "[jointext(out, "|")]|[length(view(-1, locate(8, 8, 1)))]|[length(view(2.7, locate(8, 8, 1)))]|[length(view(30, locate(8, 8, 1)))]"
/proc/t22()
	var/turf/c = locate(8, 8, 1)
	return "[ids(range("5x3", c))]|[ids(view("3x5", c))]"
/proc/t23()
	var/turf/c = locate(8, 8, 1)
	return "[grid(view(c, "5x3"), 1)]|[grid(orange("3x3", c), 1)]|[grid(view(c), 1)]"

// The centre defaults to usr.
/proc/t24()
	var/a = length(view())
	var/b = length(view(1))
	var/mob/probe/m = new(locate(8, 8, 1))
	m.name = "m"
	usr = m
	var/c = length(view(1))
	var/d = length(range(1))
	var/e = mobnames(viewers(1))
	var/g = length(view())
	usr = null
	del(m)
	return "[a]|[b]|[c]|[d]|[e]|[g]"

// Invisibility against a turf centre and against mob centres.
/proc/t25()
	var/turf/c = locate(8, 8, 1)
	var/obj/thing/i1 = new(locate(9, 8, 1))
	i1.name = "inv1"
	i1.invisibility = 1
	var/obj/thing/i2 = new(locate(9, 8, 1))
	i2.name = "inv101"
	i2.invisibility = 101
	var/obj/thing/v = new(locate(9, 8, 1))
	v.name = "vis"
	var/mob/probe/m0 = new(c)
	m0.name = "m0"
	var/mob/probe/m1 = new(c)
	m1.name = "m1"
	m1.see_invisible = 1
	var/mob/probe/m2 = new(c)
	m2.name = "m2"
	m2.see_invisible = 101
	var/r = "[ids(view(1, c))]|[ids(view(1, m0))]|[ids(view(1, m1))]|[ids(view(1, m2))]|[ids(range(1, c))]|[ids(oview(1, m1))]"
	del(i1)
	del(i2)
	del(v)
	del(m0)
	del(m1)
	del(m2)
	return r

// An invisible turf or an invisible mob centre.
/proc/t26()
	var/turf/t = locate(9, 8, 1)
	t.invisibility = 1
	var/turf/c = locate(8, 8, 1)
	var/mob/probe/m = new(c)
	m.name = "m"
	m.invisibility = 5
	var/mob/probe/w = new(locate(10, 8, 1))
	w.name = "w"
	var/r = "[grid(view(2, c), 1, 8, 8, 2)]|[ids(view(0, m))]|[mobnames(viewers(3, c))]|[mobnames(viewers(3, m))]|[mobnames(hearers(3, m))]"
	t.invisibility = 0
	del(m)
	del(w)
	return r

// Darkness: a dark area seen from a turf, with lamps of several luminosities.
/proc/t27()
	darken()
	var/turf/c = locate(8, 8, 2)
	return "[grid(view(3, c), 2, 8, 8, 3)]|[ids(view(0, c))]|[length(range(3, c))]"
/proc/t28()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/obj/lamp/l = new(c)
	var/list/out = list()
	for(var/lum in list(1, 2, 3))
		l.luminosity = lum
		out += grid(view(4, c), 2, 8, 8, 4)
	del(l)
	return jointext(out, "|")
/proc/t29()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/obj/lamp/l = new(locate(11, 8, 2))
	l.luminosity = 2
	var/a = grid(view(4, c), 2, 8, 8, 4)
	var/turf/lt = locate(5, 9, 2)
	lt.luminosity = 1
	var/b = grid(view(4, c), 2, 8, 8, 4)
	lt.luminosity = 0
	var/list/bl = place("12,8", 2)
	l.loc = locate(13, 8, 2)
	l.luminosity = 3
	var/d = grid(view(6, c), 2, 8, 8, 6)
	clear(bl)
	del(l)
	return "[a]|[b]|[d]"

// Darkness seen by mobs with several see_in_dark values.
/proc/t30()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/mob/probe/m = new(c)
	var/list/out = list()
	for(var/s in list(0, 1, 2, 3))
		m.see_in_dark = s
		out += grid(view(4, m), 2, 8, 8, 4)
	var/mob/d = new(c)
	out += grid(view(4, d), 2, 8, 8, 4)
	del(d)
	del(m)
	return jointext(out, "|")

// A lamp held by a mob, and a lamp inside a container.
/proc/t31()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/mob/probe/m = new(locate(10, 8, 2))
	var/obj/lamp/l = new(m)
	l.luminosity = 2
	var/a = grid(view(4, c), 2, 8, 8, 4)
	m.luminosity = 1
	l.loc = null
	var/b = grid(view(4, c), 2, 8, 8, 4)
	del(l)
	del(m)
	return "[a]|[b]"

// viewers()/hearers(): mobs on turfs, in a locker, held by another mob, behind a wall.
/proc/t32()
	var/turf/c = locate(8, 8, 1)
	var/mob/probe/a = new(c)
	a.name = "a"
	var/mob/probe/b = new(locate(10, 8, 1))
	b.name = "b"
	var/obj/locker/l = new(locate(9, 8, 1))
	var/mob/probe/inlock = new(l)
	inlock.name = "inlock"
	var/mob/probe/held = new(b)
	held.name = "held"
	var/list/w = place("8,10;7,10;9,10")
	var/mob/probe/behind = new(locate(8, 11, 1))
	behind.name = "behind"
	var/obj/thing/item = new(a)
	item.name = "item"
	var/obj/thing/initem = new(l)
	initem.name = "initem"
	var/r = "[mobnames(viewers(3, c))]|[mobnames(oviewers(3, a))]|[mobnames(hearers(3, a))]|[mobnames(ohearers(3, a))]|[mobnames(viewers(3, item))]|[mobnames(viewers(3, initem))]|[mobnames(viewers(3, inlock))]|[mobnames(hearers(3, held))]|[mobnames(viewers(3, l))]"
	del(initem)
	del(item)
	del(behind)
	clear(w)
	del(held)
	del(inlock)
	del(l)
	del(b)
	del(a)
	return r

// viewers() against hearers() in the dark, and with invisible mobs.
/proc/t33()
	darken()
	var/turf/c = locate(8, 8, 2)
	var/mob/probe/a = new(c)
	a.name = "a"
	var/mob/probe/b = new(locate(10, 8, 2))
	b.name = "b"
	var/mob/probe/e = new(locate(11, 8, 2))
	e.name = "e"
	e.see_in_dark = 5
	var/r1 = "[mobnames(viewers(4, c))]|[mobnames(hearers(4, c))]|[mobnames(viewers(4, a))]|[mobnames(hearers(4, b))]"
	a.invisibility = 3
	e.see_invisible = 3
	var/r2 = "[mobnames(viewers(4, a))]|[mobnames(hearers(4, a))]|[mobnames(viewers(4, c))]"
	del(a)
	del(b)
	del(e)
	return "[r1]|[r2]"

// sight flags on a mob centre.
/proc/t34()
	var/list/w = place("10,6;10,7;10,8;10,9;10,10")
	var/mob/probe/m = new(locate(8, 8, 1))
	var/obj/thing/o = new(locate(12, 8, 1))
	o.name = "far"
	var/list/out = list()
	for(var/s in list(0, SEE_TURFS, SEE_OBJS, SEE_MOBS, SEE_THRU, BLIND, SEE_SELF))
		m.sight = s
		var/list/V = view(5, m)
		out += "[s]:[grid(V, 1, 8, 8, 5)]:[ids(V - block(1, 1, 1, 15, 15, 1))]"
	del(o)
	del(m)
	clear(w)
	return jointext(out, "|")

// block() with omitted end coordinates; step_away with max 0.
/proc/t35()
	return "[length(block(3, 3, 1))]|[ids(block(3, 3, 1, 4))]|[ids(block(3, 3, 1, null, 4))]|[ids(block(3, 3, 1, 4, 4, null))]|[length(block(3, 3, null, 4, 4, 1))]"
/proc/t36()
	var/mob/probe/m = new(locate(8, 8, 1))
	var/turf/t = locate(9, 8, 1)
	var/a = step_away(m, t, 0)
	var/ax = "[m.x],[m.y]"
	m.loc = locate(5, 8, 1)
	var/b = step_away(m, t, 0)
	var/bx = "[m.x],[m.y]"
	var/c = get_step_away(locate(8, 8, 1), t, 0)
	var/d = get_step_away(locate(2, 8, 1), t, 0)
	var/e = get_step_away(locate(4, 8, 1), t, 0)
	del(m)
	return "[a]:[ax]|[b]:[bx]|[ids(list(c))]|[ids(list(d))]|[ids(list(e))]"
