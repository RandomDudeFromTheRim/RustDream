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

/world/New()
	var/f = "oracle_worldstate.txt"
	text2file("T1=[t1()]\n", f)
	measure()
	text2file("sleep_time=[read_measurement()]\n", f)
	text2file("T2=[t2()]\n", f)
	world.log << "WORLDSTATE_DONE"
