// filter() values and atom.filters as server code sees them, against dd.exe.
/obj/fp

/proc/t1()
	var/F = filter(type = "blur", size = 2)
	var/dm_filter/D = F
	return "[F]|[D.type]|[D.size]|[isnull(F)]|[istype(F, /dm_filter)]"

/proc/t2()
	var/obj/fp/O = new
	var/F = filter(type = "blur", size = 2)
	O.filters += F
	var/dm_filter/G = O.filters[1]
	. = "[length(O.filters)]|[G.size]|[G == F]|[G]"
	del(O)

/proc/t3()
	var/F = filter(type = "outline", size = 1, color = "#000000")
	return "[F]"

/proc/t4()
	var/F = filter(type = "drop_shadow")
	return "[F]"

/proc/t5()
	var/obj/fp/O = new
	O.filters = list(filter(type = "blur", size = 1), filter(type = "outline", size = 3))
	var/a = length(O.filters)
	O.filters -= O.filters[1]
	var/dm_filter/G = O.filters[1]
	. = "[a]|[length(O.filters)]|[G.type]|[G.size]"
	del(O)

/proc/t6()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1)
	var/dm_filter/G = O.filters[1]
	G.size = 5
	var/dm_filter/H = O.filters[1]
	. = "[H.size]|[H]"
	del(O)

/proc/t7()
	try
		var/F = filter(type = "bogus")
		return "ok=[F]|[isnull(F)]"
	catch(var/exception/e)
		return "err=[e.name]"

/proc/t8()
	var/F = filter(type = "color", color = list(1, 0, 0, 0, 1, 0, 0, 0, 1))
	var/G = filter(type = "color", color = "#ff0000", space = FILTER_COLOR_HSV)
	return "[F]|[G]"

/proc/t9()
	var/dm_filter/F = filter(type = "wave", x = 1, size = 2, offset = 0.5, flags = WAVE_SIDEWAYS)
	return "[F]|[F.x]|[F.y]|[F.flags]"

/proc/t10()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1)
	O.filters += filter(type = "blur", size = 1)
	var/n = length(O.filters)
	O.filters = null
	. = "[n]|[length(O.filters)]|[islist(O.filters)]"
	del(O)

/world/New()
	var/out = ""
	for (var/i in 1 to 12)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_filterprobe.txt")

// Not checked: how a filter prints once it has been added to an atom. dd.exe gives
// "" for some and "filter(type=<string table id>, size=)" for others (a blur stays
// "", an outline did not), which looks like it depends on the world's string table.
/proc/t11()
	var/obj/fp/O = new
	var/dm_filter/F = filter(type = "outline", size = 1, color = "#ff0000")
	O.filters += F
	var/dm_filter/G = O.filters[1]
	. = "[F.size]|[G.color]|[G.size]|[G.type]"
	del(O)

/proc/t12()
	var/obj/fp/O = new
	var/dm_filter/F = filter(type = "color", color = "white")
	O.filters += F
	O.filters += F
	. = "[length(O.filters)]|[O.filters[1] == O.filters[2]]"
	del(O)
