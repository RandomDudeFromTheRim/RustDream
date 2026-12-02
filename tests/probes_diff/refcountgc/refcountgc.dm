// maintained refcount auto-reclamation, Del on zero refs, args_list, appearance refs
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "refcountgc probe"
	tick_lag = 1
	maxx = 2
	maxy = 2
	maxz = 1

var/global/gc_del_log = ""

/datum/gc_d
	var/tag_id = "d"
	var/datum/other

/datum/gc_d/Del()
	gc_del_log += "[tag_id];"
	..()

/obj/gc_o
	var/tag_id = "o"

/obj/gc_o/Del()
	gc_del_log += "[tag_id];"
	..()

/proc/make_and_drop_datum()
	var/datum/gc_d/d = new
	d.tag_id = "helper"
	return 1

// T1: setting last local reference to null runs Del() without calling refcount().
/proc/t1()
	gc_del_log = ""
	var/datum/gc_d/d = new
	d.tag_id = "local"
	var/before = gc_del_log
	d = null
	return "[before]|[gc_del_log]"

// T2: returning from a helper proc drops its local and runs Del() without refcount().
/proc/t2()
	gc_del_log = ""
	make_and_drop_datum()
	return "[gc_del_log]"

// T3: dropping last reference to a list reclaims the list and runs Del() on items.
/proc/t3()
	gc_del_log = ""
	var/datum/gc_d/d = new
	d.tag_id = "inlist"
	var/list/L = list(d)
	d = null
	var/mid = gc_del_log
	L = null
	return "[mid]|[gc_del_log]|[L]"

// T4: /obj in nullspace runs Del() when last ref drops; /obj on turf is held by turf.contents.
/proc/t4()
	gc_del_log = ""
	var/obj/gc_o/o1 = new
	o1.tag_id = "nullobj"
	o1 = null
	var/after_null = gc_del_log
	var/turf/T = locate(1, 1, 1)
	var/obj/gc_o/o2 = new(T)
	o2.tag_id = "turfobj"
	o2 = null
	return "[after_null]|[gc_del_log]"

// T5: accessing `args` keeps args_list alive even after f.cache changes, and doesn't double-count args.
/proc/check_args_alive(datum/gc_d/x)
	var/n = args.len
	var/datum/gc_d/dummy = new
	dummy.tag_id = "tmp"
	dummy = null
	var/rc = refcount(x)
	return "[n]|[args.len]|[args[1] == x]|[rc]"

/proc/t5()
	gc_del_log = ""
	var/datum/gc_d/d = new
	d.tag_id = "arg"
	var/res = check_args_alive(d)
	return "[res]|[gc_del_log]"

// T6: mutating args[1] = null drops the arg reference.
/proc/mutate_args_null(datum/gc_d/x)
	var/before = refcount(x)
	args[1] = null
	return "[before]|[refcount(x)]"

/proc/t6()
	var/datum/gc_d/d = new
	var/res = mutate_args_null(d)
	return "[res]|[refcount(d)]"

// T7: overlays/appearance refcount behavior for a list and an image.
/proc/t7()
	var/obj/o = new
	var/list/L = list("foo")
	o.overlays = L
	var/rcL = refcount(L)
	var/image/I = image(icon = null, icon_state = "bar")
	o.overlays += I
	var/rcI = refcount(I)
	return "[rcL]|[rcI]"

// T8: unreachable reference cycle does not trigger Del() (pure refcounting).
/proc/t8()
	gc_del_log = ""
	var/datum/gc_d/a = new
	var/datum/gc_d/b = new
	a.tag_id = "ca"
	b.tag_id = "cb"
	a.other = b
	b.other = a
	a = null
	b = null
	return "[gc_del_log]"

// T9: del(a) clears a's fields and cascades Del() to b if b's refcount hits 0.
/proc/t9()
	gc_del_log = ""
	var/datum/gc_d/a = new
	var/datum/gc_d/b = new
	a.tag_id = "pa"
	b.tag_id = "pb"
	a.other = b
	b = null
	var/before = gc_del_log
	del(a)
	return "[before]|[gc_del_log]"

// T10: mob with key set is not auto-GC'd when local ref drops; keyless mob is.
/mob/gc_m
	var/tag_id = "m"

/mob/gc_m/Del()
	gc_del_log += "[tag_id];"
	..()

/proc/drop_mobs()
	var/mob/gc_m/m1 = new
	m1.tag_id = "keyless"
	var/mob/gc_m/m2 = new
	m2.tag_id = "keyed"
	m2.key = "TestKey"
	return 1

/proc/t10()
	gc_del_log = ""
	drop_mobs()
	return "[gc_del_log]"

// T11: Del() without ..() retains the datum's owning fields at count zero.
/datum/gc_noparent
	var/datum/other

/datum/gc_noparent/Del()
	gc_del_log += "np;"

/proc/make_noparent(datum/gc_d/child)
	var/datum/gc_noparent/p = new
	p.other = child
	return 1

/proc/t11()
	gc_del_log = ""
	var/datum/gc_d/c = new
	c.tag_id = "c"
	make_noparent(c)
	c = null
	var/obj/dummy = new
	dummy.name = "x"
	return "[gc_del_log]"
