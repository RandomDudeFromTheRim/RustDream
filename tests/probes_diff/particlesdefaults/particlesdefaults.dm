// /particles built-in var defaults
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "particlesdefaults probe"
	tick_lag = 1

/particles/custom
	width = 50
	count = 7

/proc/show(v)
	if (isnull(v)) return "null"
	if (isnum(v)) return "n[v]"
	if (istext(v)) return "t[v]"
	if (ispath(v)) return "p[v]"
	if (islist(v))
		var/list/L = v
		return "list([jointext(L, ",")])"
	if (istype(v, /vector))
		var/vector/x = v
		return "vec[x.len]([x.x],[x.y],[x.z])"
	if (istype(v, /matrix))
		var/matrix/M = v
		return "matrix([M.a],[M.b],[M.c],[M.d],[M.e],[M.f])"
	return "o[v]"

/proc/dump(particles/P)
	var/list/out = list()
	for (var/name in P.vars)
		if (name == "vars") continue
		out += "[name]=[show(P.vars[name])]"
	return jointext(out, ";")

/proc/t1()
	return dump(new /particles)

/proc/t2()
	return dump(new /particles/custom)

/proc/t3()
	var/particles/P = new
	return "[P]|[P.type]|[P.parent_type]|[istype(P, /datum)]"

/proc/t4()
	var/particles/P = new
	P.width = 12
	P.position = generator("num", 1, 1)
	return "[P.width]|[istype(P.position, /generator)]|[initial(P.width)]"

/proc/t5()
	var/particles/P = new
	return "[show(P.width)]|[show(P.height)]|[show(P.count)]|[show(P.spawning)]|[show(P.bound1)]|[show(P.bound2)]|[show(P.scale)]|[show(P.grow)]"

/proc/t6()
	var/particles/custom/P = new
	return "[show(P.width)]|[show(P.height)]|[show(P.count)]|[show(P.spawning)]|[show(P.bound1)]|[show(P.lifespan)]|[show(P.friction)]"
