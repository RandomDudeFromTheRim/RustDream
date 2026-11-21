/world
	name = "Initial Field Probe"
	tick_lag = 1

/datum/ifbase
	var/list/entries = list("a")
	var/num = 1
	var/text = "start"

	New()
		. = ..()
		entries += "b"
		num = 2
		text = "changed"

/datum/ifchild
	parent_type = /datum/ifbase
	var/list/extra = list("x")

	New()
		. = ..()
		extra += "y"

/proc/show(var/list/L)
	if (isnull(L))
		return "null"
	return L.Join(",")

/proc/t1()
	var/datum/ifchild/C = new
	return "cur=[show(C.entries)]|[C.num]|[C.text]|extra=[show(C.extra)]|init=[show(initial(C.entries))]|[initial(C.num)]|[initial(C.text)]|iextra=[show(initial(C.extra))]|"

/proc/t2()
	var/datum/ifbase/B = new
	B.entries = list("z")
	B.num = 9
	B.text = "own"
	return "cur=[show(B.entries)]|[B.num]|[B.text]|init=[show(initial(B.entries))]|[initial(B.num)]|[initial(B.text)]|"

/proc/t3()
	var/datum/ifbase/B = new
	var/datum/ifchild/C = new
	return "basecur=[show(B.entries)]|baseinit=[show(initial(B.entries))]|childcur=[show(C.entries)]|childinit=[show(initial(C.entries))]|same=[initial(B.entries) == initial(C.entries)]|"

/world/New()
	var/f = "oracle_initialfield.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	text2file("T3=[t3()]\n", f)
	world.log << "INITIALFIELD_DONE"
