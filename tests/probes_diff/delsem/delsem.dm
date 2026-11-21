// del() on datums, lists and atoms: Del() runs, and every reference reads as null.
var/global/del_log = ""

/datum/ds_thing
	var/datum/other
	var/n = 1

/datum/ds_thing/Del()
	del_log += "Del([n])"
	..()

/obj/ds_obj/Del()
	del_log += "ObjDel"
	..()

/proc/t1()
	del_log = ""
	var/datum/ds_thing/d = new
	var/datum/ds_thing/e = d
	var/list/L = list(d)
	del(d)
	return "[del_log]|[isnull(d)]|[isnull(e)]|[L.len]|[isnull(L[1])]"

/proc/t2()
	del_log = ""
	var/datum/ds_thing/a = new
	var/datum/ds_thing/b = new
	b.n = 2
	a.other = b
	del(b)
	return "[del_log]|[isnull(a.other)]"

/proc/t3()
	del_log = ""
	var/obj/ds_obj/o = new
	var/obj/ds_obj/p = o
	del(o)
	return "[del_log]|[isnull(p)]"

// Not covered: del(list) nulls every reference to the list in dd.exe (isnull of
// another reference is 1); rustyond leaves lists alone.
/proc/t4()
	del_log = ""
	var/datum/ds_thing/d = new
	var/list/L = list(d)
	del(d)
	del(d)
	return "[del_log]|[length(L)]"

/proc/t5()
	del_log = ""
	var/datum/ds_thing/d = new
	var/datum/ds_thing/e = d
	del(e)
	return "[del_log]|[d ? "live" : "gone"]|[istype(d, /datum/ds_thing)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\n", "oracle_delsem.txt")
