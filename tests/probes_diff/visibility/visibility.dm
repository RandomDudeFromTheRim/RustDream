// view/oview/viewers/hearers line of sight, lighting, invisibility and sight flags.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// z1 is a lit area, z2 and z3 are unlit (area luminosity 0). Checks build their
// walls from opaque objs and delete everything they create.

/world
	name = "visibility probe"
	tick_lag = 1
	view = 4

/turf/floor
/area/lit
/area/dark
	luminosity = 0
/obj/block
	opacity = 1
/obj/lamp
	luminosity = 2
/obj/thing
/obj/ghost
	invisibility = 1
/obj/abstract
	invisibility = 101
/mob/eye
/mob/eye/ghost
	invisibility = 1

var/list/made = list()

/proc/mk(type, x, y, z)
	var/atom/movable/a = new type(locate(x, y, z))
	made += a
	return a

/proc/blocks(z, list/coords)
	for (var/i = 1; i < coords.len; i += 2)
		mk(/obj/block, coords[i], coords[i + 1], z)

/proc/cleanup()
	for (var/atom/movable/a in made)
		a.loc = null
		del(a)
	made = list()

// The turfs of L within r of (7,7) as rows from the top: # in the list, . not.
/proc/mask(list/L, z, r = 4)
	var/s = ""
	for (var/y = 7 + r; y >= 7 - r; y--)
		for (var/x = 7 - r; x <= 7 + r; x++)
			var/turf/t = locate(x, y, z)
			if (t in L)
				s += "#"
			else
				s += "."
		if (y > 7 - r)
			s += "|"
	return s

/proc/label(atom/a)
	if (isturf(a))
		return "[a.x],[a.y]"
	if (isarea(a))
		return "area"
	if (istype(a, /obj/block))
		return "B"
	if (istype(a, /obj/lamp))
		return "L"
	if (istype(a, /obj/thing))
		return "T"
	if (istype(a, /obj/ghost))
		return "G"
	if (istype(a, /obj/abstract))
		return "X"
	if (istype(a, /mob/eye/ghost))
		return "g"
	if (istype(a, /mob/eye))
		return "M"
	return "?"

/proc/labels(list/L)
	var/s = ""
	for (var/a in L)
		s += "[label(a)];"
	return s

/proc/masked(z, list/coords, center = null, r = 4)
	blocks(z, coords)
	if (!center)
		center = locate(7, 7, z)
	var/result = mask(view(r, center), z, r)
	cleanup()
	return result

// Line of sight in a lit area, centred on a turf.
/proc/t1()
	return masked(1, list())

/proc/t2()
	return masked(1, list(8, 7))

/proc/t3()
	return masked(1, list(8, 8))

/proc/t4()
	return masked(1, list(8, 7, 7, 8))

/proc/t5()
	return masked(1, list(3, 9, 4, 9, 5, 9, 6, 9, 7, 9, 8, 9, 9, 9, 10, 9, 11, 9))

/proc/t6()
	// A room at distance 2 with a door east.
	var/list/c = list()
	for (var/x = 5; x <= 9; x++)
		c += list(x, 5, x, 9)
	for (var/y = 6; y <= 8; y++)
		c += list(5, y)
		if (y != 7)
			c += list(9, y)
	return masked(1, c)

/proc/t7()
	return masked(1, list(8, 6, 8, 8))

/proc/t8()
	return masked(1, list(9, 6, 9, 7, 9, 8))

/proc/t9()
	return masked(1, list(6, 8, 8, 6, 9, 9, 5, 5, 10, 7, 7, 4, 4, 8, 6, 10))

/proc/t10()
	return masked(1, list(8, 9, 9, 8, 10, 7, 6, 9, 5, 8, 4, 7))

/proc/t11()
	// The centre itself opaque.
	return masked(1, list(7, 7, 9, 7))

// Ordering and contents.
/proc/t12()
	mk(/obj/thing, 7, 7, 1)
	mk(/obj/thing, 8, 8, 1)
	mk(/obj/lamp, 6, 7, 1)
	var/r = labels(view(1, locate(7, 7, 1)))
	cleanup()
	return r

/proc/t13()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 1)
	mk(/obj/thing, 7, 7, 1)
	mk(/obj/thing, 7, 8, 1)
	var/r = labels(view(1, m)) + "/" + labels(oview(1, m))
	cleanup()
	return r

// Darkness.
/proc/t14()
	return masked(2, list())

/proc/t15()
	mk(/obj/lamp, 9, 7, 2)
	return masked(2, list())

/proc/t16()
	var/obj/lamp/l = mk(/obj/lamp, 7, 7, 2)
	l.luminosity = 4
	return masked(2, list(9, 6, 9, 7, 9, 8, 5, 9))

/proc/t17()
	var/obj/lamp/l = mk(/obj/lamp, 10, 7, 2)
	l.luminosity = 3
	return masked(2, list(9, 6, 9, 7, 9, 8))

/proc/t18()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 2)
	var/r = "[m.see_in_dark]/[m.see_invisible]/[m.sight]/" + mask(view(4, m), 2)
	m.see_in_dark = 0
	r += "/" + mask(view(4, m), 2)
	m.see_in_dark = 4
	r += "/" + mask(view(4, m), 2)
	m.see_in_dark = 1
	r += "/" + mask(view(4, m), 2)
	cleanup()
	return r

/proc/t19()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 2)
	m.see_in_dark = 3
	return masked(2, list(8, 7, 6, 8), m)

/proc/t20()
	// A turf with its own luminosity.
	var/turf/t = locate(9, 9, 2)
	t.luminosity = 2
	var/r = masked(2, list())
	t.luminosity = 0
	return r

/proc/t21()
	// A lit area cell inside a dark area: z3 (7,9) moved to /area/lit.
	var/area/lit/a = locate(/area/lit)
	var/turf/t = locate(7, 9, 3)
	a.contents += t
	var/r = masked(3, list())
	var/area/dark/d = locate(/area/dark)
	d.contents += t
	return r

// Invisibility.
/proc/t22()
	var/obj/ghost/gh = mk(/obj/ghost, 8, 7, 1)
	var/obj/abstract/x = mk(/obj/abstract, 6, 7, 1)
	var/mob/eye/m = mk(/mob/eye, 7, 7, 1)
	var/r = "[gh.invisibility]/[x.invisibility]/[initial(x.invisibility)]/" + labels(view(1, locate(7, 7, 1))) + "/" + labels(view(1, m))
	m.see_invisible = 1
	r += "/" + labels(view(1, m))
	m.see_invisible = 101
	r += "/" + labels(view(1, m))
	m.see_invisible = 100
	m.sight = SEE_OBJS
	r += "/" + labels(view(1, m))
	cleanup()
	return r

// Sight flags.
/proc/t23()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 2)
	m.see_in_dark = 0
	mk(/obj/thing, 8, 7, 2)
	mk(/mob/eye, 6, 7, 2)
	blocks(2, list(7, 8))
	var/r = ""
	for (var/s in list(SEE_TURFS, SEE_OBJS, SEE_MOBS, SEE_SELF, BLIND, BLIND | SEE_SELF, SEE_TURFS | SEE_OBJS | SEE_MOBS, SEE_INFRA))
		m.sight = s
		r += "[s]:" + labels(view(1, m)) + "/"
	cleanup()
	return r

/proc/t24()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 1)
	blocks(1, list(8, 7, 7, 8, 6, 6))
	m.sight = SEE_TURFS | SEE_OBJS | SEE_MOBS
	var/r = mask(view(4, m), 1)
	m.sight = SEE_TURFS
	r += "/" + mask(view(4, m), 1)
	m.sight = SEE_THRU
	r += "/" + mask(view(4, m), 1)
	cleanup()
	return r

// Infrared.
/proc/t25()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 2)
	m.see_in_dark = 0
	var/obj/thing/h = mk(/obj/thing, 9, 7, 2)
	h.infra_luminosity = 3
	var/obj/thing/c = mk(/obj/thing, 7, 10, 2)
	c.infra_luminosity = 2
	var/r = labels(view(4, m))
	m.see_infrared = 1
	r += "/" + labels(view(4, m))
	cleanup()
	return r

// viewers and hearers.
/proc/t26()
	var/mob/eye/a = mk(/mob/eye, 9, 7, 2)
	var/mob/eye/b = mk(/mob/eye, 7, 9, 2)
	var/mob/eye/c = mk(/mob/eye, 4, 7, 2)
	var/mob/eye/d = mk(/mob/eye, 8, 8, 2)
	a.see_in_dark = 3
	b.see_in_dark = 1
	c.see_in_dark = 9
	d.see_in_dark = 0
	blocks(2, list(5, 7))
	var/turf/t = locate(7, 7, 2)
	var/r = "[viewers(4, t).len]/[hearers(4, t).len]/"
	r += "[(a in viewers(4, t))][(b in viewers(4, t))][(c in viewers(4, t))][(d in viewers(4, t))]/"
	r += "[(a in hearers(4, t))][(b in hearers(4, t))][(c in hearers(4, t))][(d in hearers(4, t))]"
	cleanup()
	return r

/proc/t27()
	var/mob/eye/a = mk(/mob/eye, 9, 7, 1)
	mk(/mob/eye/ghost, 7, 9, 1)
	var/obj/thing/box = mk(/obj/thing, 6, 6, 1)
	var/mob/eye/inside = new /mob/eye(box)
	made += inside
	var/mob/eye/me = mk(/mob/eye, 7, 7, 1)
	var/r = labels(viewers(4, me)) + "/" + labels(oviewers(4, me)) + "/" + labels(hearers(4, me)) + "/" + labels(ohearers(4, me))
	me.invisibility = 5
	a.see_invisible = 5
	r += "/" + labels(viewers(4, me))
	cleanup()
	return r

/proc/t28()
	// A lamp lighting a room through a door, seen from outside.
	var/list/c = list()
	for (var/x = 8; x <= 11; x++)
		c += list(x, 5, x, 9)
	for (var/y = 6; y <= 8; y++)
		c += list(11, y)
		if (y != 7)
			c += list(8, y)
	mk(/obj/lamp, 10, 7, 2)
	return masked(2, c, null, 5)

/proc/t29()
	// Range larger than the map and a world-edge centre.
	return mask(view(3, locate(1, 1, 1)), 1, 6)

/proc/t30()
	var/obj/thing/box = mk(/obj/thing, 7, 7, 1)
	var/obj/thing/inner = new /obj/thing(box)
	made += inner
	var/r = labels(view(1, inner)) + "/" + labels(view(1, box))
	cleanup()
	return r

/proc/t31()
	// Darkness: area luminosity read back, then forced to 0 at runtime.
	var/area/dark/d = locate(/area/dark)
	var/r = "[d.luminosity]/"
	d.luminosity = 0
	var/mob/eye/m = mk(/mob/eye, 7, 7, 2)
	m.see_in_dark = 0
	r += mask(view(4, m), 2) + "/" + mask(view(4, locate(7, 7, 2)), 2)
	cleanup()
	return r

/proc/t32()
	var/mob/eye/m = mk(/mob/eye, 7, 7, 1)
	blocks(1, list(8, 7, 7, 8, 6, 6))
	var/r = ""
	for (var/s in list(SEE_PIXELS, SEE_BLACKNESS, SEE_TURFS | SEE_OBJS, SEE_THRU | BLIND))
		m.sight = s
		r += "[s]:" + mask(view(4, m), 1) + "/"
	cleanup()
	return r

/proc/t33()
	blocks(1, list(8, 7))
	var/r = labels(oview(1, locate(7, 7, 1))) + "/" + mask(oview(4, locate(7, 7, 1)), 1)
	cleanup()
	return r

/proc/t34()
	// view(client-less mob) default range and a text size.
	var/mob/eye/m = mk(/mob/eye, 7, 7, 1)
	var/r = mask(view(m), 1, 5) + "/" + mask(view("5x3", m), 1, 5)
	cleanup()
	return r

/proc/t35()
	// viewers/hearers of things in containers.
	var/mob/eye/holder = mk(/mob/eye, 7, 7, 1)
	var/mob/eye/other = mk(/mob/eye/ghost, 8, 7, 1)
	var/obj/thing/held = new /obj/thing(holder)
	made += held
	var/mob/eye/pet = new /mob/eye/ghost(holder)
	made += pet
	var/obj/thing/box = mk(/obj/thing, 6, 6, 1)
	var/mob/eye/in1 = new /mob/eye(box)
	var/mob/eye/ghost/in2 = new /mob/eye/ghost(box)
	made += in1
	made += in2
	var/r = labels(viewers(2, held)) + "/" + labels(hearers(2, held)) + "/" + labels(viewers(2, pet)) + "/" + labels(viewers(2, in1)) + "/" + labels(hearers(2, in1)) + "/" + labels(viewers(2, holder)) + "/" + labels(view(1, in1)) + "/" + labels(view(1, pet))
	other.sight = SEE_MOBS
	r += "/" + labels(viewers(2, in1))
	cleanup()
	return r

/mob/eye/dark5
	see_in_dark = 5
/mob/eye/dark5/mobs
	sight = SEE_MOBS
/mob/eye/full
	sight = SEE_MOBS | SEE_OBJS | SEE_TURFS | SEE_SELF
	see_invisible = 30
/mob/eye/high
	sight = SEE_PIXELS | SEE_THRU | SEE_BLACKNESS | SEE_INFRA
/mob/eye/high/child
	see_invisible = 7
/mob/eye/infra
	see_infrared = 1

/proc/vision(type)
	var/mob/m = new type
	var/r = "[m.sight],[m.see_in_dark],[m.see_invisible],[m.see_infrared];"
	del(m)
	return r

/proc/t37()
	// Vision vars read back from compiled mob types.
	return vision(/mob) + vision(/mob/eye/dark5) + vision(/mob/eye/dark5/mobs) + vision(/mob/eye/full) + vision(/mob/eye/high) + vision(/mob/eye/high/child) + vision(/mob/eye/infra)

/proc/t36()
	// viewers with sight flags, through walls.
	var/mob/eye/a = mk(/mob/eye, 9, 7, 1)
	var/mob/eye/b = mk(/mob/eye/ghost, 7, 9, 1)
	blocks(1, list(8, 7, 7, 8, 8, 8))
	var/mob/eye/me = mk(/mob/eye, 7, 7, 1)
	var/turf/t = locate(7, 7, 1)
	var/r = labels(viewers(4, me)) + "/" + labels(viewers(4, t))
	a.sight = SEE_MOBS
	b.sight = SEE_TURFS
	r += "/" + labels(viewers(4, me)) + "/" + labels(viewers(4, t)) + "/" + labels(hearers(4, me))
	a.sight = BLIND
	me.sight = BLIND
	r += "/" + labels(viewers(4, me)) + "/" + labels(hearers(4, me))
	cleanup()
	return r
