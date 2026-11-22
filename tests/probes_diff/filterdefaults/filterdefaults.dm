// Values a filter reads back for parameters its filter() call did not give:
// the engine's per-type defaults (FilterBase default setter), and writes to them.
/obj/fd

// rays' size default is half the world icon width (32 here, not 16).
/world
	icon_size = 64

// dm_filter does not declare these for the compiler; `:` needs some type that does.
/datum/fd_names
	var/density
	var/threshold
	var/factor

/proc/show(v)
	return isnull(v) ? "null" : "[v]"

// A filter has no `vars` list, so each parameter is read by name.
/proc/rd(F, list/names)
	. = ""
	for (var/n in names)
		var/v
		switch (n)
			if ("size") v = F:size
			if ("x") v = F:x
			if ("y") v = F:y
			if ("offset") v = F:offset
			if ("color") v = F:color
			if ("density") v = F:density
			if ("threshold") v = F:threshold
			if ("factor") v = F:factor
			if ("flags") v = F:flags
			if ("alpha") v = F:alpha
			if ("repeat") v = F:repeat
			if ("radius") v = F:radius
			if ("falloff") v = F:falloff
		. += "[n]=[show(v)];"

/proc/t1()
	return rd(filter(type = "radial_blur"), list("size", "x", "y", "offset"))

/proc/t2()
	return rd(filter(type = "angular_blur"), list("size", "x", "y", "offset"))

/proc/t3()
	return rd(filter(type = "drop_shadow"), list("size", "x", "y", "offset", "color"))

/proc/t4()
	return rd(filter(type = "rays"), list("size", "x", "y", "density", "threshold", "flags", "offset"))

/proc/t5()
	return rd(filter(type = "bloom", alpha = 100), list("size", "offset", "threshold", "alpha"))

/proc/t6()
	return rd(filter(type = "bloom"), list("size", "offset", "threshold", "alpha"))

// Not checked: rays `factor` reads back the threshold slot in dd.exe (the
// getter's quirk; the wire sends the factor slot), which rustyond does not copy.
/proc/t7()
	var/F = filter(type = "bloom", threshold = "#ff8000")
	. = rd(F, list("threshold", "alpha"))
	F:alpha = 7
	. += rd(F, list("threshold", "alpha"))
	F:threshold = "#00ff0010"
	. += rd(F, list("threshold", "alpha"))

/proc/t8()
	return rd(filter(type = "outline"), list("size", "color", "flags"))

/proc/t9()
	return rd(filter(type = "ripple"), list("size", "x", "y", "repeat", "radius", "falloff", "flags"))

/proc/t10()
	var/dm_filter/F = filter(type = "drop_shadow")
	F.x = 3
	return rd(F, list("x", "y", "size"))

/proc/t11()
	var/obj/fd/O = new
	O.filters += filter(type = "drop_shadow", size = 2)
	var/dm_filter/G = O.filters[1]
	G.y = 4
	. = rd(O.filters[1], list("x", "y", "size"))
	del(O)

/proc/t12()
	return rd(filter(type = "wave"), list("size", "x", "y", "offset", "flags"))

/world/New()
	var/out = ""
	for (var/i in 1 to 12)
		var/r
		try
			r = call("/proc/t[i]")()
		catch(var/exception/e)
			r = "err=[e.name]"
		out += "T[i]=[r]\n"
	text2file(out, "oracle_filterdefaults.txt")
