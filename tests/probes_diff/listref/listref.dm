/world
	name = "list ref probe"
	tick_lag = 1

/proc/t1()
	var/list/L = list("a", "b", "c")
	var/r = ref(L)
	var/x = locate(r)
	return "islist=[islist(x)]|len=[length(x)]|same=[ref(x)==r]|v=[x[2]]"

/proc/t2()
	var/list/L = list("a" = 1, "b" = 2)
	var/r = ref(L)
	var/x = locate(r)
	return "islist=[islist(x)]|len=[length(x)]|same=[ref(x)==r]|b=[x["b"]]"

/proc/t3()
	var/list/L = list()
	var/r = ref(L)
	var/x = locate(r)
	return "islist=[islist(x)]|len=[length(x)]|same=[ref(x)==r]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\n", "oracle_listref.txt")
	world.log << "LISTREF_DONE"
