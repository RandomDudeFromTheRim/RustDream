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

// Assigning anything that is not a list (here a text entry) empties the list.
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

// Index assignment on an overlays list.
/proc/t46()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays[1] = "c"
	var/x = o.overlays[1]
	return "[o.overlays.len] [states(o.overlays)] [istext(x)]"

/proc/t47()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays.Swap(1, 2)
	return states(o.overlays)

/proc/t48()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays.Splice(1, 2, "x", "y")
	var/x = o.overlays[1]
	return "[o.overlays.len] [states(o.overlays)] [istext(x)]"

/proc/t49()
	var/obj/o = new
	o.overlays += "a"
	o.overlays.len = 3
	return "[o.overlays.len] [isnull(o.overlays[3])]"

// A mutable appearance holding itself, and a cycle of two.
/proc/t50()
	var/mutable_appearance/m = new
	m.icon_state = "m"
	m.overlays += m
	var/obj/o = new
	o.overlays += m
	var/a = o.overlays[1]
	return "[o.overlays.len] [a:overlays.len] [a:icon_state]"

/proc/t51()
	var/mutable_appearance/a = new
	var/mutable_appearance/b = new
	a.icon_state = "a"
	b.icon_state = "b"
	a.overlays += b
	b.overlays += a
	var/obj/o = new
	o.overlays += a
	var/x = o.overlays[1]
	var/y = x:overlays[1]
	return "[x:icon_state] [y:icon_state] [y:overlays.len]"

// appearance_flags survive into the overlay appearance.
/proc/t52()
	var/obj/o = new
	var/mutable_appearance/m = new
	m.appearance_flags = RESET_COLOR | KEEP_TOGETHER
	o.overlays += m
	return o.overlays[1]:appearance_flags

// image() with a dir argument, new /image with one, and image() of an atom.
/proc/t53()
	var/obj/o = new
	o.overlays += image(null, null, "s", 5, 4)
	return d(o.overlays[1])

/proc/t54()
	var/obj/o = new
	o.overlays += new /image(null, null, "s", 5, 4)
	return d(o.overlays[1])

/proc/t55()
	var/obj/thing/t = new
	t.dir = 8
	var/obj/o = new
	o.overlays += image(t)
	return d(o.overlays[1])

// A transform matrix changed after the overlay was taken.
/proc/t56()
	var/matrix/M = matrix()
	M.Scale(2)
	var/mutable_appearance/m = new
	m.transform = M
	var/obj/o = new
	o.overlays += m
	M.Scale(3)
	var/obj/p = new
	p.overlays += m
	return "[o.overlays[1]:transform:a] [p.overlays[1]:transform:a] [o.overlays[1] == p.overlays[1]]"

// Growing an overlays list through len, and shrinking it.
/proc/t57()
	var/obj/o = new
	o.overlays += "a"
	o.overlays.len = 3
	return o.overlays.len

/proc/t58()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	o.overlays.len = 1
	return states(o.overlays)

// Nested mutable appearances convert all the way down.
/proc/t59()
	var/mutable_appearance/a = new
	var/mutable_appearance/b = new
	var/mutable_appearance/c = new
	c.icon_state = "c"
	b.overlays += c
	a.overlays += b
	var/obj/o = new
	o.overlays += a
	var/x = o.overlays[1]
	var/y = x:overlays[1]
	return "[y:overlays.len] [y:overlays[1]:icon_state]"

// Cut and Splice return values.
/proc/t60()
	var/obj/o = new
	o.overlays += "a"
	o.overlays += "b"
	var/r = o.overlays.Splice(2, 0, "c")
	var/c = o.overlays.Cut()
	return "[isnull(r)] [r] [c] [o.overlays.len]"

// Editing the matrix read back from a mutable appearance leaves an overlay taken
// earlier alone.
/proc/t61()
	var/mutable_appearance/m = new
	m.transform = matrix(2, 0, 0, 0, 2, 0)
	var/obj/o = new
	o.overlays += m
	var/matrix/X = m.transform
	X.Scale(3)
	var/obj/p = new
	p.overlays += m
	// X.Scale leaves m alone as dd.exe does; transformread T1-T11 pins the copy.
	return "[o.overlays[1]:transform:a]"

// An explicit image dir survives a mutable-appearance copy.
/proc/t62()
	var/obj/o = new
	var/image/i = image(null, null, "s", 5, 4)
	var/mutable_appearance/m = new(i)
	o.overlays += m
	return d(o.overlays[1])

// An explicit dir of 0 clears the dir metadata, so the overlay keeps dir 0.
/proc/t63()
	var/obj/o = new
	o.overlays += image(null, null, "s", 5, 0)
	return d(o.overlays[1])

// A runtime dir write after an explicit image dir keeps the explicit dir.
/proc/t64()
	var/obj/o = new
	var/image/i = image(null, null, "s", 5, 4)
	i.dir = 8
	o.overlays += i
	return d(o.overlays[1])

// A resource-backed icon source makes a mutable appearance visible, so it
// matches the image built from that icon (the suit-storage radial path).
/proc/t65()
	var/icon/I = icon('probe.dmi', "nothing")
	var/image/i = image(I, null, "nothing", 5)
	var/mutable_appearance/m = new(I)
	m.icon_state = "nothing"
	m.layer = 5
	m.plane = FLOAT_PLANE
	var/obj/o = new
	o.overlays += i
	o.overlays += m
	return "[o.overlays.len] [d(o.overlays[1])] [d(o.overlays[2])] [o.overlays[1] == o.overlays[2]] [e(o.overlays[1])] [e(o.overlays[2])]"

// An explicit dir on an image built straight from a DMI file survives overlays.
/proc/t66()
	var/image/i = image('probe.dmi', null, "nothing", 5, 4)
	var/obj/o = new
	o.overlays += i
	return "[d(o.overlays[1])] [e(o.overlays[1])]"

// A mutable appearance copied from a visible image keeps that image's visibility.
/proc/t67()
	var/image/i = image('probe.dmi', null, "nothing", 5, 4)
	var/mutable_appearance/m = new(i)
	var/obj/o = new
	o.overlays += i
	o.overlays += m
	return "[o.overlays.len] [o.overlays[1] == o.overlays[2]] [d(o.overlays[2])]"

// A mutable appearance constructed from an icon differs from a source-less one
// with the same fields: the constructed resource-backed appearance is visible.
/proc/t68()
	var/icon/I = icon('probe.dmi', "nothing")
	var/mutable_appearance/m = new(I)
	m.icon_state = "nothing"
	m.layer = 5
	m.plane = FLOAT_PLANE
	var/mutable_appearance/n = new
	n.icon = I
	n.icon_state = "nothing"
	n.layer = 5
	n.plane = FLOAT_PLANE
	var/obj/o = new
	o.overlays += m
	o.overlays += n
	return "[d(o.overlays[1])] [d(o.overlays[2])] [o.overlays[1] == o.overlays[2]] [e(o.overlays[1])] [e(o.overlays[2])]"

// Explicit release performance workload; the differential driver does not call it.
/proc/bench()
    var/image/I = new
    I.icon_state = "bench"
    I.overlays += "overlay"
    var/reference = I.appearance
    var/matches = 0
    for(var/i in 1 to 100000)
        matches += I.appearance == reference
    return matches == 100000 ? 100 : 0
/proc/t69()
	var/icon/resource = icon('probe.dmi', "nothing")
	var/image/decoded = image(resource)
	var/image/file = image('probe.dmi')
	var/mutable_appearance/copied = new(resource)
	var/mutable_appearance/empty = new
	var/obj/o = new
	o.overlays += list(decoded, file, copied, empty)
	var/list/out = list()
	for(var/entry in list(decoded, file, copied, empty))
		out += "[entry:mouse_drop_pointer]/[entry:appearance:mouse_drop_pointer]"
	for(var/entry in o.overlays)
		out += "[entry:mouse_drop_pointer]"
	return jointext(out, "|")
