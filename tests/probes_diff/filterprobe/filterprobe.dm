// filter() values and atom.filters as server code sees them, against dd.exe.
/obj/fp

/proc/err(x)
	if (istype(x, /exception))
		var/exception/e = x
		return "ERR:[e.name]"
	return "ok:[x]"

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

/proc/t13()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "outline", size = 2, name = "other")
	var/dm_filter/F = O.filters["ray"]
	var/dm_filter/G = O.filters["other"]
	. = "[isnull(F)]|[F.type]|[F.size]|[isnull(G)]|[G.type]|[G.size]|[isnull(O.filters["missing"])]|[length(O.filters)]"
	del(O)

/proc/t14()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	animate(O.filters["ray"], size = 5, time = 10)
	animate(size = 2, time = 10)
	var/dm_filter/F = O.filters["ray"]
	. = "[isnull(F)]|[length(O.filters)]"
	del(O)

/proc/t15()
	var/obj/fp/O = new
	O.filters = list(filter(type = "blur", size = 1, name = "ray"), filter(type = "blur", size = 2, name = "ray"))
	var/dm_filter/F = O.filters["ray"]
	. = "[length(O.filters)]|[F.size]"
	del(O)

// Named lookup must not add a key to the vector or to `in`.
/proc/t16()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/list/seen = list()
	for (var/F in O.filters)
		var/dm_filter/D = F
		seen += "[D.type]:[D.size]"
	var/has = ("ray" in O.filters)
	. = "[length(O.filters)]|[seen.len]|[has]|[isnull(O.filters["ray"])]"
	del(O)

// A named direct write replaces the existing entry and keeps the lookup.
/proc/t17()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/N = filter(type = "blur", size = 5, name = "ray")
	O.filters["ray"] = N
	var/dm_filter/G = O.filters["ray"]
	. = "[length(O.filters)]|[isnull(G)]|[G.size]|[O.filters[1].size]"
	del(O)

/proc/t18()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters -= "ray"
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]"
	del(O)

// A positional write rebuilds the name index.
/proc/t19()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters[1] = filter(type = "blur", size = 9, name = "other")
	. = "[O.filters[1].size]|[isnull(O.filters["ray"])]|[isnull(O.filters["other"])]"
	del(O)

// A plain list copy keeps the name lookup without copying the name into items.
/proc/t20()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/list/L = O.filters.Copy()
	. = "[length(L)]|[isnull(L["ray"])]"
	del(O)

// A named write to an absent name does nothing at all.
/proc/t21()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/N = filter(type = "blur", size = 7, name = "new")
	O.filters["new"] = N
	var/dm_filter/G = O.filters["new"]
	var/size = 0
	if (!isnull(G))
		size = G.size
	. = "[length(O.filters)]|[isnull(G)]|[size]|[O.filters[1].size]"
	del(O)

// Replacing a named entry with an unnamed filter clears the old name lookup.
/proc/t22()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/N = filter(type = "blur", size = 7)
	O.filters["ray"] = N
	var/dm_filter/G = O.filters["ray"]
	var/size = 0
	if (!isnull(G))
		size = G.size
	. = "[length(O.filters)]|[isnull(G)]|[size]|[O.filters[1].size]"
	del(O)

// Does += with a duplicate name replace or append?
/proc/t23()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	var/dm_filter/F = O.filters["ray"]
	. = "[length(O.filters)]|[O.filters[1].size]|[F.size]"
	del(O)

// A copied list has its own vector and must not mutate the owner's live list.
/proc/t24()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/list/L = O.filters.Copy()
	L[1] = filter(type = "blur", size = 9, name = "other")
	. = "[L[1].size]|[O.filters[1].size]|[isnull(O.filters["ray"])]|[isnull(L["other"])]"
	del(O)

// A non-filter named write must not corrupt the name index.
/proc/t25()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	try
		O.filters["ray"] = 5
	catch (var/e)
		var/exception/E = e
		return "ERR:[E.name]"
	var/dm_filter/G = O.filters["ray"]
	var/size = 0
	if (!isnull(G))
		size = G.size
	. = "[length(O.filters)]|[isnull(G)]|[size]|[O.filters[1].size]"
	del(O)

// A named write into an empty filter list.
/proc/t26()
	var/obj/fp/O = new
	try
		O.filters["ray"] = filter(type = "blur", size = 4, name = "ray")
	catch (var/e)
		var/exception/E = e
		return "ERR:[E.name]"
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]"
	del(O)

// What order does += put filters in?
/proc/t27()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "a")
	O.filters += filter(type = "blur", size = 2, name = "b")
	O.filters += filter(type = "blur", size = 3, name = "c")
	. = "[length(O.filters)]|[O.filters[1].size]|[O.filters[2].size]|[O.filters[3].size]"
	del(O)

// Three same-name += writes: order and which one the name resolves to.
/proc/t28()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	O.filters += filter(type = "blur", size = 3, name = "ray")
	var/dm_filter/F = O.filters["ray"]
	. = "[length(O.filters)]|[O.filters[1].size]|[O.filters[2].size]|[O.filters[3].size]|[F.size]"
	del(O)

// Direct named write after duplicate-name +=.
/proc/t29()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	O.filters["ray"] = filter(type = "blur", size = 5, name = "ray")
	var/dm_filter/F = O.filters["ray"]
	. = "[length(O.filters)]|[O.filters[1].size]|[O.filters[2].size]|[F.size]"
	del(O)

// Positional write to one shared entry after duplicate-name +=.
/proc/t30()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	O.filters[1] = filter(type = "blur", size = 9, name = "other")
	. = "[length(O.filters)]|[O.filters[1].size]|[O.filters[2].size]|[isnull(O.filters["ray"])]|[isnull(O.filters["other"])]"
	del(O)

// Does changing a filter's name update the list's name index?
/proc/t31()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/F = O.filters["ray"]
	F.vars["name"] = "new"
	. = "[isnull(O.filters["ray"])]|[isnull(O.filters["new"])]|[O.filters[1].vars["name"]]"
	del(O)

/proc/t32()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/F = O.filters["ray"]
	F.vars["name"] = "new"
	O.filters += filter(type = "blur", size = 2, name = "ray")
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]|[isnull(O.filters["new"])]|[O.filters[1].vars["name"]]|[O.filters[2].size]"
	del(O)

// -= by name and by object after duplicate-name +=.
/proc/t33()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	O.filters -= "ray"
	var/size = 0
	if (length(O.filters))
		size = O.filters[1].size
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]|[size]"
	del(O)

/proc/t34()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	var/dm_filter/F = O.filters[1]
	O.filters -= F
	var/size = 0
	if (length(O.filters))
		size = O.filters[1].size
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]|[size]"
	del(O)

// += with a list of filters follows the same duplicate-name rule.
/proc/t35()
	var/obj/fp/O = new
	O.filters += list(filter(type = "blur", size = 1, name = "ray"), filter(type = "blur", size = 2, name = "ray"))
	var/dm_filter/F = O.filters["ray"]
	. = "[length(O.filters)]|[O.filters[1].size]|[O.filters[2].size]|[F.size]"
	del(O)

// Assigning one atom's filters to another follows the whole-list rule.
/proc/t36()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	var/obj/fp/P = new
	P.filters = O.filters
	var/dm_filter/F = P.filters["ray"]
	. = "[length(P.filters)]|[P.filters[1].size]|[F.size]|[length(O.filters)]|[O.filters[1].size]"
	del(O)
	del(P)

// An alias of the live list must behave like the owner's filters var.
/proc/t37()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/list/L = O.filters
	L[1] = filter(type = "blur", size = 9, name = "other")
	. = "[O.filters[1].size]|[L[1].size]|[isnull(O.filters["ray"])]|[isnull(L["other"])]"
	del(O)

// A named write replacing duplicates with an unnamed filter.
/proc/t38()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	O.filters["ray"] = filter(type = "blur", size = 5)
	. = "[length(O.filters)]|[O.filters[1].size]|[O.filters[2].size]|[isnull(O.filters["ray"])]"
	del(O)

// A non-filter positional write on the live list.
/proc/t39()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	try
		O.filters[1] = 5
	catch (var/e)
		return err(e)
	. = "[length(O.filters)]|[O.filters[1]]|[isnull(O.filters["ray"])]"
	del(O)

// A filter has no vars pseudo-list at all.
/proc/t40()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/F = O.filters[1]
	try
		return "ok:[isnull(F.vars)]"
	catch (var/e)
		return err(e)

/proc/t41()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/F = O.filters[1]
	try
		F.vars["size"] = 9
	catch (var/e)
		return err(e)
	. = "[F.size]"
	del(O)

// A null positional write removes the entry.
/proc/t42()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters[1] = null
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]"
	del(O)

// A held proxy falls back to its old stub once the named filter is removed.
/proc/t43()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	var/dm_filter/F = O.filters[1]
	O.filters -= "ray"
	. = "[F.size]|[O.filters[1].size]"
	del(O)

// A var write through an older duplicate-name proxy changes the newest filter.
/proc/t44()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	O.filters += filter(type = "blur", size = 2, name = "ray")
	O.filters[1].size = 9
	. = "[O.filters[1].size]|[O.filters[2].size]|[O.filters["ray"].size]"
	del(O)

// A scalar filter through vars["filters"] is normalised like A.filters = F.
/proc/t45()
	var/obj/fp/O = new
	O.vars["filters"] = filter(type = "outline", size = 2, name = "ray")
	var/list/L = O.vars["filters"]
	L["ray"].size = 7
	. = "[length(O.filters)]|[isnull(O.filters["ray"])]|[O.filters[1].size]"
	del(O)

// A held proxy to a replaced filter rejects writes with `bad filter`.
/proc/t46()
	var/obj/fp/O = new
	O.filters += filter(type = "blur", size = 1, name = "ray")
	var/dm_filter/F = O.filters[1]
	O.filters[1] = filter(type = "blur", size = 7, name = "other")
	try
		F.size = 9
	catch (var/e)
		return err(e)
	. = "[F.size]|[O.filters[1].size]|[isnull(O.filters["ray"])]"
	del(O)

/world/New()
	var/out = ""
	for (var/i in 1 to 46)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_filterprobe.txt")
