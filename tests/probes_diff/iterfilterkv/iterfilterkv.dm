// Typed key iteration (`for (var/turf/T, v in L)`) carries the same IterLoad
// atom filter as the single-variable form. dd.exe drops non-matching keys and
// their values; rustyond used to keep both.

/world
	name = "iterfilterkv probe"
	tick_lag = 1
	maxx = 4
	maxy = 4
	maxz = 1

/obj/box

/proc/t1()
	var/list/L = list()
	L[locate(1, 1, 1)] = 1
	L[new /obj/box] = 2
	var/list/out = list()
	for (var/turf/T, v in L)
		out += "[T.type]=[v]"
	return jointext(out, ",")

/proc/t2()
	var/list/L = list(locate(2, 1, 1), new /obj/box)
	var/list/out = list()
	for (var/obj/O, v in L)
		out += "[O.type]=[v]"
	return jointext(out, ",")
