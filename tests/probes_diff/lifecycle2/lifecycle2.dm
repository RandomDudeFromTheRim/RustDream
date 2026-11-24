// sleep(-n), deleted-src sleepers, world/Tick and mapped atom New() order.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Checks that sleep run on rustyond as --exec-seq chains (run_diff.ps1 seqSpecs).
// Map (lifecycle2.dmm): 3x2x1 of /turf/lc in /area/lc, an /obj/lc at (1,2,1)
// and (3,1,1), a /mob/lc at (2,1,1) and an /obj/lc/inner inside nothing.

/world
	name = "lifecycle2 probe"
	tick_lag = 1
	// The wall-clock burns below must not yield to dd.exe's infinite-loop guard.
	loop_checks = 0
	maxx = 3
	maxy = 2
	maxz = 2

var/global/list/order = list("global")
var/global/ticks = 0
var/global/ran = "no"
var/global/ticks_at = 0
var/global/lc_timer_ran = 0
var/global/lc_backlog_result = ""
var/global/lc_drain_markers = ""
var/global/lc_drain_start = 0
var/global/lc_nan_result = ""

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

// A long tick alone is not a backlog: dd.exe's sleep(-1) checks timer lateness,
// not world.tick_usage. Burn past 100% and keep the proc on the same tick.
/proc/t5_pre()
	return "ready"
/proc/lc_burn_tick()
	var/i = 0
	while (world.tick_usage < 150 && i < 1000000)
		i++
	return i
/proc/t5()
	var/t = world.time
	lc_burn_tick()
	var/hot = world.tick_usage > 100
	sleep(-1)
	return "hot=[hot]|m1=[world.time - t]"

// With an armed tick timer and a 7 ds wall-clock burn, sleep(-1) must not cost a
// tick. dd.exe may either continue (no eligible timer overdue) or park with the
// zero wake byond-re proves for the backlogged case; both read as m1=0 here.
// spawn(1) forces the global tick timer to stay armed over the burn.
/proc/lc_burn_ds(delay)
	var/start = world.timeofday
	var/i = 0
	while (world.timeofday - start < delay && i < 20000000)
		i++
	return i
/proc/t6()
	var/t = world.time
	var/start = world.timeofday
	lc_timer_ran = 0
	spawn(1)
		lc_timer_ran = 1
	lc_burn_ds(7)
	var/burned = world.timeofday - start >= 7
	sleep(-1)
	lc_backlog_result = "burned=[burned]|m1=[world.time - t]"
	return lc_backlog_result
/proc/t6_get()
	return lc_backlog_result

// Wake-0 drain ordering: dd.exe resumes the two spawn(0) bodies before the
// sleep(0) caller, all on the same tick. This pins rustyond's single due-task
// drain without depending on the wall-clock backlog probe.
/proc/t7()
	var/t = world.time
	lc_drain_start = t
	lc_drain_markers = ""
	spawn(0)
		lc_drain_markers += ",a@[world.time - lc_drain_start]"
	spawn(0)
		lc_drain_markers += ",b@[world.time - lc_drain_start]"
	sleep(0)
	lc_backlog_result = "order=[lc_drain_markers]|m1=[world.time - t]"
	return lc_backlog_result
/proc/t7_get()
	return lc_backlog_result

// FloatTos4c(NaN) clamps to zero in dd.exe, so sleep(NaN) zero-wakes. Make the
// NaN through a proc so dd.exe cannot fold the arithmetic at compile time.
/proc/lc_id(x)
	return x
/proc/lc_inf()
	return lc_id(1e30) * lc_id(1e30)
/proc/lc_nan()
	return lc_inf() - lc_inf()
/proc/t8()
	var/t = world.time
	var/n = lc_nan()
	var/is_nan = isnan(n)
	sleep(n)
	lc_nan_result = "nan=[is_nan]|m1=[world.time - t]"
	return lc_nan_result
/proc/t8_get()
	return lc_nan_result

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
