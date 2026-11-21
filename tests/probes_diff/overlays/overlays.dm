// overlays/underlays: entries become appearances, list ops, nesting
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "overlays probe"
	tick_lag = 1

/obj/thing
	name = "thing"
	icon_state = "ts"
	layer = 5
	dir = 4

/obj/other
	name = "other"
	icon_state = "os"

/proc/d(a)
	if (isnull(a))
		return "null"
	return "[a:name]|[a:icon_state]|[a:layer]|[a:plane]|[a:dir]|[a:pixel_x]|[a:overlays.len]|[a:underlays.len]"

/proc/states(list/L)
	var/list/out = list()
	for (var/x in L)
		out += "[x:icon_state]"
	return jointext(out, ",")

// A text entry is an icon_state appearance.
/proc/t1()
	var/obj/o = new
	o.overlays += "a"
	return "[o.overlays.len] [d(o.overlays[1])]"

// A type path snapshots its prototype.
/proc/t2()
	var/obj/o = new
	o.overlays += /obj/thing
	return d(o.overlays[1])

// An object snapshots the object.
/proc/t3()
	var/obj/o = new
	var/obj/thing/t = new
	t.dir = 8
	t.pixel_x = 3
	o.overlays += t
	t.icon_state = "changed"
	return d(o.overlays[1])

/proc/t4()
	var/obj/o = new
	var/mutable_appearance/m = new
	m.icon_state = "ma"
	m.layer = 7
	m.dir = 1
	o.overlays += m
	m.icon_state = "after"
	return d(o.overlays[1])

/proc/t5()
	var/obj/o = new
	var/image/i = image(null, "im", layer = 9)
	o.overlays += i
	return d(o.overlays[1])

// Duplicates are kept; -= removes one.
/proc/t6()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "a"
	var/n = o.overlays.len
	o.overlays -= "a"
	return "[n] [o.overlays.len]"

/proc/t7()
	var/obj/o = new
	o.overlays += /obj/thing
	o.overlays += /obj/other
	o.overlays -= /obj/thing
	return states(o.overlays)

// Assignment copies.
/proc/t8()
	var/obj/o = new
	var/list/L = list("a", "b")
	o.overlays = L
	L += "c"
	return "[o.overlays.len] [o.overlays == L] [states(o.overlays)]"

/proc/t9()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays += "c"
	o.overlays.Insert(1, "z")
	var/s1 = states(o.overlays)
	o.overlays.Remove("b")
	var/s2 = states(o.overlays)
	o.overlays.Cut()
	return "[s1] [s2] [o.overlays.len]"

// Overlays of overlays nest.
/proc/t10()
	var/obj/p = new
	p.icon_state = "p"
	p.overlays += "x"
	var/obj/o = new
	o.overlays += p
	p.overlays += "y"
	var/a = o.overlays[1]
	return "[a:overlays.len] [states(a:overlays)] [p.overlays.len]"

/proc/t11()
	var/obj/o = new
	o.overlays += null
	return "[o.overlays.len]"

/proc/t12()
	var/obj/o = new
	o.overlays += list("a", "b")
	return "[o.overlays.len] [states(o.overlays)]"

// Equal appearances are the same value.
/proc/t13()
	var/obj/o = new
	var/obj/p = new
	o.overlays += "a"
	p.overlays += "a"
	return "[o.overlays[1] == p.overlays[1]]"

/proc/t14()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays -= o.overlays[1]
	return states(o.overlays)

/proc/t15()
	var/obj/o = new
	o.underlays += "u"
	o.underlays += /obj/thing
	return "[o.underlays.len] [d(o.underlays[1])] [d(o.underlays[2])]"

/proc/t16()
	var/obj/o = new
	o.overlays += "a"
	var/list/c = o.overlays.Copy()
	return "[c.len] [states(c)] [o.overlays.Find("a")]"

/proc/t17()
	var/obj/o = new
	o.overlays += "a"
	return "[o.overlays[1]]|[istype(o.overlays[1], /image)]|[istype(o.overlays[1], /mutable_appearance)]"

/proc/t18()
	var/obj/o = new
	o.overlays.Add("a", "b")
	o.overlays |= "a"
	return "[o.overlays.len] [states(o.overlays)]"

/proc/t19()
	var/obj/o = new
	o.overlays += "a"
	o.overlays = null
	return "[o.overlays ? o.overlays.len : "null"]"

/proc/t20()
	var/obj/o = new
	o.icon_state = "base"
	o.overlays += o
	return d(o.overlays[1])

// An overlay snapshot carries the source atom's overlays as they were.
/proc/t21()
	var/obj/p = new
	p.overlays += "x"
	var/mutable_appearance/m = new(p)
	p.overlays += "y"
	return "[m.overlays.len] [states(m.overlays)]"

// The same appearance added from different sources is one entry value.
/proc/t22()
	var/obj/o = new
	var/mutable_appearance/m = new
	m.icon_state = "a"
	m.layer = FLOAT_LAYER
	m.plane = FLOAT_PLANE
	o.overlays += m
	o.overlays -= "a"
	return "[o.overlays.len]"

/proc/t23()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays += "a"
	o.overlays -= "a"
	return states(o.overlays)

/proc/t24()
	var/obj/o = new
	o.overlays += 5
	return "[o.overlays.len]"

/proc/e(a)
	return "[a:icon]|[a:alpha]|[a:color]|[a:invisibility]|[a:mouse_opacity]|[a:appearance_flags]|[a:blend_mode]|[a:density]|[a:opacity]"

// A dir set at runtime on an obj is dropped from its overlay snapshot.
/proc/t25()
	var/obj/o = new
	var/obj/p = new
	p.dir = 4
	p.dir = 2
	o.overlays += p
	var/obj/thing/t = new
	o.overlays += t
	var/obj/q = new
	q.dir = 2
	o.overlays += q
	return "[o.overlays[1]:dir] [o.overlays[2]:dir] [o.overlays[3]:dir]"

/proc/t26()
	var/obj/o = new
	var/image/i = image(null, "im")
	i.dir = 4
	o.overlays += i
	return "[o.overlays[1]:dir]"

/proc/t27()
	var/obj/o = new
	var/mutable_appearance/m = new
	m.icon_state = "q"
	o.overlays += m
	var/mutable_appearance/n = new
	n.dir = 2
	o.overlays += n
	return "[o.overlays[1]:dir] [o.overlays[2]:dir]"

/proc/t28()
	var/obj/o = new
	o.overlays += null
	o.overlays += 5
	return "[d(o.overlays[1])] [d(o.overlays[2])] [e(o.overlays[1])] [o.overlays[1] == o.overlays[2]]"

/proc/t29()
	var/obj/o = new
	o.icon = 'probe.dmi'
	o.overlays += "a"
	o.overlays += 'probe.dmi'
	return "[e(o.overlays[1])] [d(o.overlays[2])] [e(o.overlays[2])]"

/proc/t30()
	var/obj/o = new
	o.overlays += list("a", "b", "a")
	o.overlays -= list("a", "b")
	return states(o.overlays)

/proc/t31()
	var/mob/m = new
	m.dir = 8
	var/obj/o = new
	o.overlays += m
	return "[d(o.overlays[1])] [e(o.overlays[1])]"

/proc/t32()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	var/list/L = o.overlays
	L += "c"
	L -= "a"
	return "[o.overlays.len] [states(o.overlays)]"

/proc/t33()
	var/obj/o = new
	var/obj/thing/t = new
	t.alpha = 100
	t.color = "#ff0000"
	o.overlays += t
	return e(o.overlays[1])

/proc/t34()
	var/obj/o = new
	o.underlays += "a"
	o.underlays += "b"
	o.underlays.Insert(1, "c")
	o.underlays -= "a"
	return states(o.underlays)

/proc/t35()
	var/obj/o = new
	o.overlays += /obj/thing
	var/mutable_appearance/m = new(o)
	o.overlays.Cut()
	return "[m.overlays.len] [states(m.overlays)] [o.overlays.len]"

/proc/t36()
	var/obj/o = new
	o.overlays += "a"
	var/obj/p = new
	p.overlays = o.overlays
	o.overlays += "b"
	return "[p.overlays.len] [o.overlays.len]"

/datum/proc/probe_hello()
	return "hello [src.type]"

// A datum proc called on an overlay entry of a mutable appearance.
/proc/t38()
	var/mutable_appearance/m = new
	m.overlays += "a"
	var/out = ""
	for (var/mutable_appearance/c as anything in m.underlays + m.overlays)
		out += "[c.probe_hello()]"
	return out

/proc/t39()
	var/mutable_appearance/m = new
	m.overlays += "a"
	var/c = m.overlays[1]
	return "[istype(c, /datum)] [istype(c, /mutable_appearance)] [istype(c, /image)]"

/proc/t40()
	var/mutable_appearance/m = new
	var/mutable_appearance/k = new
	k.icon_state = "k"
	m.overlays += "a"
	m.overlays += k
	m.overlays += /obj/thing
	var/a = m.overlays[1]
	var/b = m.overlays[2]
	var/c = m.overlays[3]
	return "[a]|[c]|[b == k]|[istype(b, /mutable_appearance)]|[isnull(b) ? "" : b:icon_state]"

/proc/t41()
	var/obj/o = new
	o.overlays += "a"
	var/list/L = o.overlays + o.underlays
	var/x = L[1]
	return "[x]|[istext(x)]|[x:icon_state]"

/proc/t42()
	var/image/i = image(null, "base")
	var/mutable_appearance/k = new
	i.overlays += k
	i.overlays += "s"
	return "[i.overlays[1] == k]|[i.overlays[2]]"

/proc/t43()
	var/mutable_appearance/m = new
	var/mutable_appearance/k = new
	k.icon_state = "k"
	m.overlays += k
	var/obj/o = new
	o.overlays += m
	var/a = o.overlays[1]
	var/inner = a:overlays[1]
	return "[a:overlays.len]|[inner]|[inner == k]|[inner:icon_state]"

/proc/t37()
	var/obj/o = new
	var/obj/p = new
	p.overlays += "x"
	o.overlays += p
	var/obj/q = new
	q.overlays += "x"
	return "[o.overlays[1] == q.appearance] [p.appearance == q.appearance]"

// Assigning a single entry (not a list) replaces the list with that one entry.
/proc/t44()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays = "c"
	return "[o.overlays.len] [states(o.overlays)]"

/proc/t45()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays.Cut(1, 2)
	var/s1 = states(o.overlays)
	o.overlays.len = 0
	return "[s1] [o.overlays.len]"
