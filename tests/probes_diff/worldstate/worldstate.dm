/world
	name = "World State Probe"
	tick_lag = 1

var/global/result

/proc/t1()
	var/w = world
	return "name=[w:name]|lag=[world.tick_lag]|fps=[world.fps]|dims=[world.maxx],[world.maxy],[world.maxz]|time=[isnum(world.time)]|port=[isnum(world.port)]|host=[isnull(world.host)]|log=[isfile(world.log)]"

/proc/measure()
	var/start = world.time
	sleep(3)
	result = "[world.time-start]"

/proc/read_measurement()
	return result

/proc/t2()
	world.tick_lag = 2
	var/slow = "[world.fps]/[world.tick_lag]"
	world.fps = 20
	return "[slow]/[world.fps]/[world.tick_lag]"

// world.system_type and the OS constants (ported from byond-re tests/world-system-type).
/proc/t3()
	return "system_type=\[[world.system_type]\]|is_win=[world.system_type == MS_WINDOWS]|MS_WINDOWS=\[[MS_WINDOWS]\]|UNIX=\[[UNIX]\]|istext=[istext(world.system_type)]"

// Resume order of spawn(0), spawn(1), sleep(0) and sleep(2), with times relative to the
// start (ported from byond-re tests/smoke-sleep-order). rustyond runs it as a seqSpecs
// chain. dd.exe runs it before t2, which changes tick_lag.
var/global/sleep_order = ""
/proc/so_go()
	sleep_order = "start"
	var/start = world.time
	spawn(0)
		sleep_order += ",spawn0@[world.time - start]"
	spawn(1)
		sleep_order += ",spawn1@[world.time - start]"
	sleep(0)
	sleep_order += ",sleep0@[world.time - start]"
	sleep(2)
	sleep_order += ",sleep2@[world.time - start]"

/proc/so_get()
	return sleep_order

/world/New()
	var/f = "oracle_worldstate.txt"
	text2file("T1=[t1()]\n", f)
	measure()
	text2file("sleep_time=[read_measurement()]\n", f)
	so_go()
	text2file("sleep_order=[so_get()]\n", f)
	text2file("T2=[t2()]\n", f)
	text2file("T3=[t3()]\n", f)
	world.log << "WORLDSTATE_DONE"
