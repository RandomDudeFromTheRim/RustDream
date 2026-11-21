// Built-in and declared vars read and written through a typepath value
// (var/obj/item/tp/P = /obj/item/tp), against dd.exe. None of these may fall
// back to src.
/world
	maxx = 3
	maxy = 3
	maxz = 1

/obj/item/tp
	name = "tp thing"
	icon_state = "st"
	var/list/stuff = list(1, 2)
	var/num = 4

/datum/tp_src
	var/num = 99
	var/x = 77

/datum/tp_src/proc/read_x()
	var/obj/item/tp/P = /obj/item/tp
	return "[P.x]|[P.y]|[P.z]|[isnull(P.loc)]|[P.num]"

/proc/rd(name)
	var/obj/item/tp/P = /obj/item/tp
	try
		return "[P.vars[name]]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t1()
	var/datum/tp_src/S = new
	return S.read_x()

/proc/t2()
	var/obj/item/tp/P = /obj/item/tp
	return "[P.name]|[P.icon_state]|[P.type]|[P.parent_type]|[P.density]|[P.layer]"

/proc/t3()
	var/obj/item/tp/P = /obj/item/tp
	try
		return "contents=[length(P.contents)]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t4()
	var/obj/item/tp/P = /obj/item/tp
	try
		P.num = 5
		return "num=[P.num]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t5()
	var/obj/item/tp/P = /obj/item/tp
	try
		P.name = "renamed"
		return "name=[P.name]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t6()
	var/obj/item/tp/P = /obj/item/tp
	try
		return "len=[P.stuff.len]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t7()
	var/obj/item/tp/P = /obj/item/tp
	try
		return "vars=[P.vars.len]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t8()
	var/obj/item/tp/P = /obj/item/tp
	try
		P.x = 2
		return "x=[P.x]"
	catch(var/exception/e)
		return "err=[e.name]"

/world/New()
	var/out = ""
	for (var/i in 1 to 9)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_typepathbuiltin.txt")

/datum/tp_holder
	var/list/items

/proc/t9()
	var/list/L = null
	var/datum/tp_holder/H = new
	var/a
	var/b
	try
		a = "[L.len]"
	catch(var/exception/e)
		a = "err=[e.name]"
	try
		b = "[H.items.len]"
	catch(var/exception/e2)
		b = "err=[e2.name]"
	return "[a]|[b]"
