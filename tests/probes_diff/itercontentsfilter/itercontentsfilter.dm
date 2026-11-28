// `for (var/turf/T in contents)` is compiled with an atom filter mask in
// IterLoad, not with a separate IsType, even though `contents` reads as a list.
// dd.exe applies that mask to the list iterator; rustyond currently ignores it.

/world
	name = "itercontentsfilter probe"
	tick_lag = 1
	maxx = 4
	maxy = 4
	maxz = 1

/area/filtertest
/obj/filterbox

/proc/setup(x)
	var/area/filtertest/A = new
	var/turf/T = locate(x, 2, 1)
	A.contents += T
	new /obj/filterbox(T)
	return A

/proc/t1()
	var/area/filtertest/A = setup(1)
	var/list/out = list()
	for (var/turf/T in A.contents)
		out += "[T.type]"
	return jointext(out, ",")

/proc/t2()
	var/area/filtertest/A = setup(2)
	var/list/out = list()
	for (var/obj/O in A.contents)
		out += "[O.type]"
	return jointext(out, ",")

/proc/t3()
	var/list/L = list(locate(3, 2, 1), new /obj/filterbox)
	var/list/out = list()
	for (var/turf/T in L)
		out += "[T.type]"
	return jointext(out, ",")

/proc/t4()
	var/area/filtertest/A = setup(4)
	var/turfs = 0
	var/objs = 0
	for (var/thing in A.contents)
		if (istype(thing, /turf))
			turfs++
		else if (istype(thing, /obj))
			objs++
	return "turf=[turfs]|obj=[objs]"
