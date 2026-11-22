// Compiled overrides of built-in vars on obj/mob/turf/area subtypes, read from an
// instance and through initial(). The DMB keeps most of these in the class's
// overriding-vars list (keyed by string id), some in class entry fields and the mob
// vision vars in the mob type table.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Map (compiledbuiltins.dmm): 5x5x1 of /turf in /area; /turf/cb at (1,1), /area/cb
// at (5,5), /obj/cb at (2,2), /mob/cbm at (2,3), /obj/hidden at (3,3),
// /mob/viewer at (3,2).

/world
	name = "compiledbuiltins probe"
	tick_lag = 1
	maxx = 5
	maxy = 5
	maxz = 1

/proc/F(v)
	if (isnull(v)) return "null"
	if (istext(v)) return "\"[v]\""
	if (isnum(v)) return "[v]"
	return "[v]?"

// Instance value / initial() value.
#define R(X, v) out += "[#v]=[F(X.v)]/[F(initial(X.v))]"

/obj/cb
	luminosity = 3
	invisibility = 101
	opacity = 1
	density = 1
	layer = 5
	plane = 2
	alpha = 100
	color = "#ff0000"
	blend_mode = 2
	pixel_x = 1
	pixel_y = 2
	pixel_z = 3
	pixel_w = 4
	mouse_opacity = 2
	appearance_flags = 8
	infra_luminosity = 4
	maptext_x = 5
	maptext_y = 6
	maptext_width = 64
	maptext_height = 48
	maptext = "mt"
	render_source = "rs"
	render_target = "rt"
	vis_flags = 2
	icon_w = 7
	icon_z = 8
	glide_size = 4
	step_size = 8
	step_x = 1
	step_y = 2
	bound_x = 3
	bound_y = 4
	bound_width = 16
	bound_height = 20
	animate_movement = 2
	gender = "male"
	suffix = "suf"
	text = "t"
	desc = "d"
	screen_loc = "1,1"
	mouse_over_pointer = 1
	mouse_drag_pointer = 2
	mouse_drop_pointer = 3
	mouse_drop_zone = 1
	override = 1
	dir = 4

// Inherits every override.
/obj/cb/child

// Sets a few back to the engine default.
/obj/cb/reset
	luminosity = 0
	invisibility = 0
	alpha = 255
	color = null
	screen_loc = null

/obj/flagbits
/obj/flagbits/am0
	animate_movement = 0
/obj/flagbits/am3
	animate_movement = 3
/obj/flagbits/amneg
	animate_movement = -1
/obj/flagbits/am4
	animate_movement = 4
/obj/flagbits/mo0
	mouse_opacity = 0
/obj/flagbits/female
	gender = "female"
/obj/flagbits/plural
	gender = "plural"
/obj/flagbits/af
	appearance_flags = 2049
/obj/flagbits/mt
	maptext_x = -5
	maptext_y = -7
	maptext_width = 1000
/obj/flagbits/named
	name = "zebra"
/obj/flagbits/named/child
	desc = "kid"

/obj/hidden
	invisibility = 101

/obj/tm
	transform = matrix(2, 0, 3, 0, 4, 5)
/obj/cm
	color = list(0.5,0,0, 0,0.5,0, 0,0,0.5, 0.1,0.2,0.3)
/obj/tm/child

/mob/cbm
	see_in_dark = 5
	see_invisible = 30
	sight = 4
	see_infrared = 1
	luminosity = 2
	invisibility = 10

/mob/cbm/child

/mob/darkonly
	see_in_dark = 7

/mob/invonly
	see_invisible = 3

/mob/infonly
	see_infrared = 1

/mob/sightonly
	sight = 4

/mob/bigsight
	sight = 1885
	see_in_dark = 200
	see_invisible = 101

/mob/lowsight
	sight = 2

/mob/bigdark
	see_in_dark = 300

/mob/viewer

/turf/cb
	luminosity = 0
	invisibility = 5
	opacity = 1
	density = 1
	layer = 2.5
	plane = -1
	alpha = 50
	color = "#00ff00"
	pixel_x = 3
	vis_flags = 4
	maptext_width = 40
	icon_w = 2

/area/cb
	luminosity = 0
	invisibility = 7
	layer = 1.5
	alpha = 60
	plane = 3
	color = "#0000ff"

/area/lit

/datum/cbd
	var/a = 1
/datum/cbd/child
	a = 2

/proc/objvars(obj/X)
	var/list/out = list()
	R(X, luminosity)
	R(X, invisibility)
	R(X, opacity)
	R(X, density)
	R(X, layer)
	R(X, plane)
	R(X, alpha)
	R(X, color)
	R(X, blend_mode)
	R(X, pixel_x)
	R(X, pixel_y)
	R(X, pixel_z)
	R(X, pixel_w)
	R(X, mouse_opacity)
	R(X, appearance_flags)
	R(X, infra_luminosity)
	R(X, maptext_x)
	R(X, maptext_y)
	R(X, maptext_width)
	R(X, maptext_height)
	R(X, maptext)
	R(X, render_source)
	R(X, render_target)
	R(X, vis_flags)
	R(X, icon_w)
	R(X, icon_z)
	R(X, glide_size)
	R(X, step_size)
	R(X, step_x)
	R(X, step_y)
	R(X, bound_x)
	R(X, bound_y)
	R(X, bound_width)
	R(X, bound_height)
	R(X, animate_movement)
	R(X, gender)
	R(X, suffix)
	R(X, text)
	R(X, desc)
	R(X, screen_loc)
	R(X, mouse_over_pointer)
	R(X, mouse_drag_pointer)
	R(X, mouse_drop_pointer)
	R(X, mouse_drop_zone)
	R(X, override)
	R(X, dir)
	return jointext(out, " ")

/proc/mobvars(mob/X)
	var/list/out = list()
	R(X, see_in_dark)
	R(X, see_invisible)
	R(X, sight)
	R(X, see_infrared)
	R(X, luminosity)
	R(X, invisibility)
	R(X, layer)
	R(X, alpha)
	return jointext(out, " ")

/proc/turfvars(turf/X)
	var/list/out = list()
	R(X, luminosity)
	R(X, invisibility)
	R(X, opacity)
	R(X, density)
	R(X, layer)
	R(X, plane)
	R(X, alpha)
	R(X, color)
	R(X, pixel_x)
	R(X, vis_flags)
	R(X, maptext_width)
	R(X, icon_w)
	return jointext(out, " ")

/proc/areavars(area/X)
	var/list/out = list()
	R(X, luminosity)
	R(X, invisibility)
	R(X, layer)
	R(X, alpha)
	R(X, plane)
	R(X, color)
	return jointext(out, " ")

// A new obj with every override.
/proc/t1()
	return objvars(new /obj/cb)

// Inherited overrides.
/proc/t2()
	return objvars(new /obj/cb/child)

// A child setting some back to the engine default.
/proc/t3()
	return objvars(new /obj/cb/reset)

// The map-loaded /obj/cb.
/proc/t4()
	var/obj/cb/O = locate(/obj/cb)
	return O ? "[O.x],[O.y] [objvars(O)]" : "none"

// A plain obj, for the engine defaults.
/proc/t5()
	return objvars(new /obj)

// Mobs: plain, compiled vision vars, inherited, only one vision var set.
/proc/t6()
	var/list/out = list()
	for (var/T in list(/mob, /mob/cbm, /mob/cbm/child, /mob/darkonly, /mob/invonly, /mob/infonly, /mob/sightonly, /mob/bigsight, /mob/lowsight, /mob/bigdark))
		var/mob/M = new T
		out += "[T]: [mobvars(M)]"
	return jointext(out, " | ")

// The map-loaded mob.
/proc/t7()
	return mobvars(locate(/mob/cbm))

// Turfs: map-loaded /turf/cb and a plain one.
/proc/t8()
	var/turf/T = locate(/turf/cb)
	return "[T ? "[T.x],[T.y] [turfvars(T)]" : "none"] | [turfvars(locate(4, 4, 1))]"

// Areas: map-loaded /area/cb, the plain /area and a new /area/lit.
/proc/t9()
	var/area/A = locate(/area/cb)
	var/area/P = locate(/area) in world
	for (var/area/x in world)
		if (x.type == /area)
			P = x
	return "[A ? areavars(A) : "no cb"] | [P ? areavars(P) : "no area"] | [areavars(new /area/lit)]"

// Datum var overrides (user vars, for comparison).
/proc/t10()
	var/datum/cbd/child/D = new
	return "[D.a]/[initial(D.a)]"

// view() hides the compiled invisibility 101 obj from a plain mob.
/proc/t11()
	var/mob/viewer/V = locate(/mob/viewer)
	var/list/out = list()
	for (var/atom/movable/A in view(V))
		out += "[A.type]"
	return jointext(sortList(out), ",")

// The same through oview() and viewers() of the hidden obj, and the cbm mob's
// see_invisible 30 view (still not 101).
/proc/t12()
	var/obj/hidden/H = locate(/obj/hidden)
	var/mob/cbm/C = locate(/mob/cbm)
	var/list/out = list()
	out += "hidden_in_oview=[(H in oview(locate(/mob/viewer)))]"
	out += "hidden_in_cbm_view=[(H in view(C))]"
	out += "cb_in_view=[((locate(/obj/cb)) in view(locate(/mob/viewer)))]"
	var/list/vw = list()
	for (var/mob/M in viewers(H))
		vw += "[M.type]"
	out += "viewers_of_hidden=[jointext(sortList(vw), ",")]"
	return jointext(out, " ")

/proc/sortList(list/L)
	var/list/R = L.Copy()
	for (var/i = 1, i <= R.len, i++)
		for (var/j = i + 1, j <= R.len, j++)
			if (sorttext(R[i], R[j]) < 0)
				R.Swap(i, j)
	return R

// The class flags word and entry fields one var at a time.
/proc/flagvars(obj/X)
	var/list/out = list()
	R(X, animate_movement)
	R(X, mouse_opacity)
	R(X, gender)
	R(X, appearance_flags)
	R(X, maptext_x)
	R(X, maptext_y)
	R(X, maptext_width)
	R(X, text)
	R(X, desc)
	return jointext(out, " ")

/proc/t13()
	var/list/out = list()
	for (var/T in typesof(/obj/flagbits))
		out += "[T]: [flagvars(new T)]"
	return jointext(out, " | ")

/proc/showval(v)
	if (istype(v, /matrix))
		var/matrix/M = v
		return "matrix([M.a],[M.b],[M.c],[M.d],[M.e],[M.f])"
	if (islist(v))
		return "list([jointext(v, ",")])"
	return F(v)

// Compiled transform and colour matrix (the class entry's float blocks).
/proc/t14()
	var/list/out = list()
	for (var/T in list(/obj/tm, /obj/tm/child, /obj/cm))
		var/obj/O = new T
		out += "[T]: transform=[showval(O.transform)] initial=[showval(initial(O.transform))] color=[showval(O.color)] initial=[showval(initial(O.color))]"
	return jointext(out, " | ")

// A compiled colour matrix read twice: the same list or a copy?
/proc/t15()
	var/obj/cm/A = new
	var/list/L = A.color
	L[1] = 9
	var/obj/cm/B = new
	return "[A.color == L] [showval(A.color)] [showval(B.color)] [showval(initial(B.color))]"

