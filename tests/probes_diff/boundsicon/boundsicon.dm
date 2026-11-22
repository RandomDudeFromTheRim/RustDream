// bounds()/obounds()/bounds_dist() with world.icon_size 16, and step_away's Max 0
// with world.view 2. Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "boundsicon probe"
	tick_lag = 1
	icon_size = 16
	view = 2
	maxx = 6
	maxy = 6
	maxz = 1

/obj/thing
/mob/walker

/proc/ids(list/L)
	var/s = ""
	for(var/atom/a in L)
		if(isturf(a))
			s += "[a.x],[a.y];"
		else
			s += "[a.name];"
	return s

/proc/t1()
	var/obj/thing/a = new(locate(3, 3, 1))
	a.name = "a"
	var/obj/thing/b = new(locate(4, 3, 1))
	b.name = "b"
	var/obj/thing/c = new(locate(5, 5, 1))
	c.name = "c"
	var/r = "[ids(bounds(a))]|[ids(obounds(a))]|[ids(bounds(a, 1))]|[ids(obounds(a, 16))]|[ids(bounds(17, 17, 16, 16, 1))]|[ids(bounds(33, 33, 17, 1, 1))]|[bounds_dist(a, b)]|[bounds_dist(a, c)]|[bounds_dist(a, a)]"
	del(a)
	del(b)
	del(c)
	return r

/proc/t2()
	var/obj/thing/a = new(locate(3, 3, 1))
	a.bound_width = 24
	a.step_x = 4
	var/r = "[ids(bounds(a))]|[ids(obounds(a))]"
	del(a)
	return r

// step_away with Max 0: the default distance.
/proc/t3()
	var/mob/walker/m = new(locate(4, 3, 1))
	var/turf/t = locate(1, 3, 1)
	var/a = step_away(m, t, 0)
	var/ax = "[m.x],[m.y]"
	m.loc = locate(3, 3, 1)
	var/b = step_away(m, t, 0)
	var/bx = "[m.x],[m.y]"
	m.loc = locate(2, 3, 1)
	var/c = step_away(m, t, 0)
	var/cx = "[m.x],[m.y]"
	var/d = get_step_away(locate(4, 3, 1), t, 0)
	var/e = get_step_away(locate(3, 3, 1), t, 0)
	var/f = get_step_away(locate(6, 3, 1), t)
	del(m)
	return "[a]:[ax]|[b]:[bx]|[c]:[cx]|[ids(list(d))]|[ids(list(e))]|[ids(list(f))]"
