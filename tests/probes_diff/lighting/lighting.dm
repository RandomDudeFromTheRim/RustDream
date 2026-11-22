// When area and atom luminosity darken view(), against dd.exe.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// z1 is /area/lit; z2 and z3 are areas compiled with luminosity 0. z3 has a mapped
// lamp (compiled luminosity 2) at (5,5) and a mapped glowing turf at (7,7).
// The checks run in order in one world and the darkness they set stays. /world sets no
// maxx/maxy/maxz: with those set, dd.exe starts on a blank map instead of this .dmm.

/world
	name = "lighting probe"
	tick_lag = 1

/turf/floor
/turf/glow
	luminosity = 1
/area/lit
/area/dark
	luminosity = 0
/area/dark2
	luminosity = 0
/obj/lamp
	luminosity = 2
/obj/thing

// The turfs of L within 3 of (5,5,z) as rows from the top: # in the list, . not.
/proc/mask(list/L, z)
	var/s = ""
	for (var/y = 8; y >= 2; y--)
		for (var/x = 2; x <= 8; x++)
			var/turf/t = locate(x, y, z)
			s += (t in L) ? "#" : "."
		s += "|"
	return s

/proc/seen(z)
	return mask(view(3, locate(5, 5, z)), z)

// A compiled area luminosity of 0 darkens the area from the start.
/proc/t1()
	return seen(2)

// The area's luminosity as DM reads it; locate(type) finds the map's area.
/proc/t2()
	var/area/A = locate(5, 5, 2).loc
	var/area/typed = locate(/area/dark)
	var/r = "[A.luminosity]/[initial(A.luminosity)]/[typed == A]/"
	typed.luminosity = 0
	return r + seen(2)

// Writing it to the area that holds the turfs darkens the view.
/proc/t3()
	var/area/A = locate(5, 5, 2).loc
	A.luminosity = 0
	return seen(2)

// A compiled-luminosity lamp made now, then a runtime luminosity.
/proc/t4()
	var/obj/lamp/l = new(locate(5, 5, 2))
	var/r = seen(2)
	l.loc = null
	del(l)
	return r

/proc/t5()
	var/obj/thing/o = new(locate(5, 5, 2))
	o.luminosity = 2
	var/r = seen(2)
	o.luminosity = 0
	r += "/" + seen(2)
	o.loc = null
	del(o)
	return r

// Mapped light sources in an area darkened at run time.
/proc/t6()
	var/area/A = locate(5, 5, 3).loc
	var/r = seen(3)
	A.luminosity = 0
	return r + "/" + seen(3)

/proc/t7()
	var/obj/lamp/l = locate() in locate(5, 5, 3)
	l.luminosity = 2
	var/r = seen(3)
	var/turf/t = locate(7, 7, 3)
	t.luminosity = 1
	return r + "/" + seen(3)

// Lit again.
/proc/t8()
	var/area/A = locate(5, 5, 2).loc
	A.luminosity = 1
	return seen(2)

// Other atoms' compiled luminosity as DM reads it.
/proc/t9()
	var/obj/lamp/l = locate() in locate(5, 5, 3)
	var/turf/t = locate(7, 7, 3)
	return "[initial(l.luminosity)]/[initial(t.luminosity)]/[l.luminosity]"
