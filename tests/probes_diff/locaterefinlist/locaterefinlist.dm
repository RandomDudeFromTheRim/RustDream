/proc/REF(input)
	if(istype(input, /datum))
		var/datum/D = input
		if(D.datum_flags & 1) // DF_USE_TAG
			if(D.tag)
				return "\[[D.tag]\]"
	return ref(input)

/world
	name = "locate ref in list probe"
	tick_lag = 1

/datum
	var/datum_flags = 0

/datum/tagged
	datum_flags = 1

/proc/t1()
	var/datum/D = new
	var/list/C = list(D)
	var/x = locate(REF(D)) in C
	return "[isnull(x)]|[x == D]"

/proc/t2()
	var/datum/D = new
	var/list/C = list(new /datum)
	var/x = locate(REF(D)) in C
	return "[isnull(x)]"

/proc/t3()
	var/list/L = list("a", "b")
	var/list/C = list(L)
	var/x = locate(REF(L)) in C
	return "[islist(x)]|[ref(x) == ref(L)]|[x[2]]"

/proc/t4()
	var/list/A = alist("a" = 1)
	var/list/C = list(A)
	var/x = locate(REF(A)) in C
	return "[islist(x)]|[ref(x) == ref(A)]|[x["a"]]"

/proc/t5()
	var/list/L = list("a")
	var/list/C = list(1, 2)
	var/x = locate(REF(L)) in C
	return "[isnull(x)]"

/proc/t6()
	var/datum/tagged/D = new
	D.tag = "alpha"
	var/list/C = list(D)
	var/x = locate(REF(D)) in C
	return "[isnull(x)]|[x == D]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\n", "oracle_locaterefinlist.txt")
	world.log << "LOCATEREFLIST_DONE"
