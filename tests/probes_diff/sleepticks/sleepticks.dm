// sleep()/spawn() delays are converted to ticks by truncation, with a one-tick
// floor for any positive delay. The `h` delay is just over one tick: rounding
// it up would stall TG's MC for two ticks forever once sleep_delta decays to a
// value that is still fractionally above 1.
/world
	name = "sleep tick rounding probe"
	tick_lag = 0.5

var/global/list/st_sleep_results = list()
var/global/list/st_spawn_results = list()

/proc/st_id(x)
	return x

/proc/st_labels()
	return list("a", "b", "c", "d", "e", "f", "g", "h")

/proc/st_sleep_one(label, delay)
	var/start = world.time
	sleep(delay)
	st_sleep_results[label] = world.time - start

/proc/st_spawn_one(label, delay)
	var/start = world.time
	spawn(delay)
		st_spawn_results[label] = world.time - start

/proc/st_go()
	st_sleep_results = list()
	var/eps = st_id(1e-7)
	spawn(0) st_sleep_one("a", st_id(0.4))
	spawn(0) st_sleep_one("b", st_id(0.5))
	spawn(0) st_sleep_one("c", st_id(0.6))
	spawn(0) st_sleep_one("d", st_id(1.0))
	spawn(0) st_sleep_one("e", st_id(1.4))
	spawn(0) st_sleep_one("f", st_id(1.5))
	spawn(0) st_sleep_one("g", st_id(1.6))
	spawn(0) st_sleep_one("h", st_id(0.5) + eps)

/proc/sp_go()
	st_spawn_results = list()
	var/eps = st_id(1e-7)
	spawn(0) st_spawn_one("a", st_id(0.4))
	spawn(0) st_spawn_one("b", st_id(0.5))
	spawn(0) st_spawn_one("c", st_id(0.6))
	spawn(0) st_spawn_one("d", st_id(1.0))
	spawn(0) st_spawn_one("e", st_id(1.4))
	spawn(0) st_spawn_one("f", st_id(1.5))
	spawn(0) st_spawn_one("g", st_id(1.6))
	spawn(0) st_spawn_one("h", st_id(0.5) + eps)

/proc/st_format(results)
	var/out = ""
	for (var/label in st_labels())
		out += "[label]=[results[label]];"
	return out

/proc/t1()
	return st_format(st_sleep_results)

/proc/t2()
	return st_format(st_spawn_results)

/world/New()
	..()
	st_go()
	sp_go()
	// Four ticks at tick_lag 0.5: enough for the 3-tick (1.6 ds) sleepers.
	sleep(2)
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_sleepticks.txt")
	world.log << "SLEEPTICKS_DONE"
