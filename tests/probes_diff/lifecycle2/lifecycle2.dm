// sleep(-n), deleted-src sleepers, world/Tick and mapped atom New() order.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Checks that sleep run on rustyond as --exec-seq chains (run_diff.ps1 seqSpecs).
// Map (lifecycle2.dmm): 3x2x1 of /turf/lc in /area/lc, an /obj/lc at (1,2,1)
// and (3,1,1), a /mob/lc at (2,1,1) and an /obj/lc/inner inside nothing.

/world
	name = "lifecycle2 probe"
	tick_lag = 1
	maxx = 3
	maxy = 2
	maxz = 2

var/global/list/order = list("global")
var/global/ticks = 0
var/global/ran = "no"
var/global/ticks_at = 0

/world/Tick()
	ticks++

/area/lc/New()
	order += "[type]([args.len])"
	..()
/turf/lc/New()
	order += "turf@[x],[y],[z]([args.len])"
	..()
/obj/lc/New(loc)
	order += "[type]@[x],[y],[z]([args.len]:[isturf(loc)])"
	..()
/area/lc/two
/obj/lc/second
/mob/lc/New()
	order += "mob@[x],[y]"
	..()

/datum/sleeper/proc/go()
	set waitfor = 0
	sleep(1)
	ran = "yes"

// sleep with a negative value does not wait when nothing is backlogged.
/proc/t1()
	var/t = world.time
	sleep(-1)
	var/a = world.time - t
	sleep(-10)
	var/b = world.time - t
	return "m1=[a]|m10=[b]"

// A sleeping proc whose src was deleted never resumes.
/proc/lc_del_start()
	ran = "no"
	var/datum/sleeper/D = new
	D.go()
	del D
	return "started"
/proc/lc_del_read()
	return "ran=[ran]"
/proc/t2()
	lc_del_start()
	sleep(3)
	return lc_del_read()

// world/Tick runs every tick.
/proc/lc_tick_start()
	ticks_at = ticks
	return "started"
/proc/lc_tick_read()
	return "ticked=[ticks > ticks_at]"
/proc/t3()
	lc_tick_start()
	sleep(3)
	return lc_tick_read()

// Map atoms get New() after global init, before world/New.
/proc/t4()
	return jointext(order, "|")
