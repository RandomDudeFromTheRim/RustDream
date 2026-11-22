// Compiled overrides of built-in appearance vars on an /obj subtype: the
// instance, initial() and an overlay snapshot all see the compiled value.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "objoverride probe"

/obj/shifted
	pixel_x = 3
	pixel_y = -2
	alpha = 128
	layer = 5
	plane = 2

/proc/t1()
	var/obj/shifted/o = new
	return "[o.pixel_x],[o.pixel_y],[o.alpha],[o.layer],[o.plane]"

/proc/t2()
	var/obj/shifted/o = new
	return "[initial(o.pixel_x)],[initial(o.alpha)],[initial(o.plane)]"

/proc/t3()
	var/obj/holder = new
	var/obj/shifted/o = new
	holder.overlays += o
	var/mutable_appearance/m = new(holder.overlays[1])
	return "[m.pixel_x],[m.pixel_y],[m.alpha],[m.plane]"

/proc/t4()
	var/obj/shifted/o = new
	var/mutable_appearance/m = new(o)
	return "[m.pixel_x],[m.alpha],[m.layer]"
