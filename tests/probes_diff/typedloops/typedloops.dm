// `for (var/T/x)` with no `in`: the compiler pushes `world` and the loop var's type
// (datum and client types; atom types use filter bits instead), and the loop visits
// every instance of that type. rustyond used to leave `world` on the stack, which
// ended an enclosing `for (i in a to b)` after one pass.

/world
	name = "typedloops probe"

/datum/thing
/datum/thing/sub
/datum/other
/obj/box

var/global/list/keep = list()

/proc/setup()
	if (!keep.len)
		keep += new /datum/thing
		keep += new /datum/thing/sub
		keep += new /datum/other

/proc/t1()
	setup()
	var/s = ""
	for (var/datum/thing/T)
		s += "[T.type];"
	return s

/proc/t2()
	setup()
	var/n = 0
	for (var/datum/other/O)
		n++
	return n

/proc/t3()
	var/s = ""
	for (var/client/C)
		s += "c"
	return "clients=[s]"

/proc/t4()
	setup()
	var/s = ""
	for (var/i in 1 to 3)
		for (var/client/C)
			s += "c"
		for (var/datum/thing/T)
			s += "t"
		s += "[i]"
	return s

/proc/t5()
	var/s = ""
	for (var/i in 1 to 6 step 2)
		for (var/client/C)
			s += "c"
		s += "[i]"
	return s

/proc/t6()
	setup()
	var/s = ""
	var/list/L = list(1, "a", new /obj/box, new /datum/thing, /obj/box)
	for (var/obj/O in L)
		s += "[O.type];"
	for (var/datum/thing/T in L)
		s += "[T.type];"
	return s
