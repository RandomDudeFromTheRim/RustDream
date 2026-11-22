// Class record fields that every DMB version gate carries (name, desc, text, suffix,
// icon_state, dir, density/opacity flags, layer, var tables, procs and verbs). Run it as
// compiled and through run_diff -DmbRewrite to check that dd.exe and rustyond read
// 514/515-shaped worlds the same way. Not checked here because rustyond does not take
// them from the class record yet (docs/audit/loaders.md "Class fields dropped"):
// invisibility and mouse_opacity (packed in the flags word), maptext_width/height/x/y,
// and the mob sight/see_in_dark/see_invisible from the mob-type table.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "classrecord probe"
	tick_lag = 1
	maxx = 3
	maxy = 3
	maxz = 1

/obj/thing
	name = "thing name"
	desc = "a thing"
	text = "T"
	suffix = "sfx"
	icon_state = "st"
	dir = EAST
	density = 1
	opacity = 1
	layer = 3.5
	var/foo = 7
	var/list/bar = list(1, 2)
	verb/poke()
		set src in view()
		return 1
	proc/answer()
		return 42

/obj/thing/sub
	layer = 4
	foo = 9
	name = "sub name"

/proc/t1()
	var/obj/thing/o = new
	return "[o.name]|[o.desc]|[o.text]|[o.suffix]|[o.icon_state]|[o.dir]|[o.density]|[o.opacity]"

/proc/t2()
	var/obj/thing/o = new
	return "[o.layer]|[o.foo]|[length(o.bar)]|[o.answer()]"

/proc/t3()
	var/obj/thing/sub/o = new
	return "[o.name]|[o.layer]|[o.foo]|[o.dir]|[o.answer()]|[o.verbs.len]"

/proc/t4()
	var/obj/thing/sub/o = new
	return "[initial(o.layer)]|[initial(o.name)]|[world.view]|[world.icon_size]|[world.tick_lag]"
