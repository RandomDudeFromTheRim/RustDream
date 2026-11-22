/world
	name = "Filter Remove Probe"
	tick_lag = 1

// A.filters -= x: which entry goes (LocSub_filters). Each check prints the
// filters left, as name:x.

/obj/holder

/proc/left(atom/A)
	var/list/out = list()
	for(var/F in A.filters)
		out += "[F:name]:[F:x]"
	return jointext(out, ",")

/proc/fresh()
	var/obj/holder/A = new
	A.filters = list(
		filter(type = "drop_shadow", x = 1, name = "a"),
		filter(type = "drop_shadow", x = 2),
		filter(type = "drop_shadow", x = 3, name = "a"),
		filter(type = "drop_shadow", x = 2))
	return A

// Text removes the last filter of that name.
/proc/t1()
	var/obj/holder/A = fresh()
	A.filters -= "a"
	return left(A)

// A standalone filter removes the last entry with equal parameters.
/proc/t2()
	var/obj/holder/A = fresh()
	A.filters -= filter(type = "drop_shadow", x = 2)
	return left(A)

// A standalone filter equal to nothing removes nothing.
/proc/t3()
	var/obj/holder/A = fresh()
	A.filters -= filter(type = "drop_shadow", x = 9)
	return left(A)

// A number removes nothing.
/proc/t4()
	var/obj/holder/A = fresh()
	A.filters -= 2
	return left(A)

// Another atom's entry is matched by parameters.
/proc/t5()
	var/obj/holder/A = fresh()
	var/obj/holder/B = new
	B.filters = filter(type = "drop_shadow", x = 1, name = "a")
	A.filters -= B.filters[1]
	return left(A)

// An entry of A's own named list goes by its name: the last "a".
/proc/t6()
	var/obj/holder/A = fresh()
	A.filters -= A.filters[1]
	return left(A)

/world/New()
	var/f = "oracle_filterremove.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	text2file("T3=[t3()]\n", f)
	text2file("T4=[t4()]\n", f)
	text2file("T5=[t5()]\n", f)
	text2file("T6=[t6()]\n", f)
	world.log << "FILTERREMOVE_DONE"
