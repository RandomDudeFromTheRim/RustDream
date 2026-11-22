// shutdown() and del world: the calling proc keeps running; world/Del runs once
// Each /proc/tN is one check; its return value is compared with dd.exe's.
//
// dd.exe runs every tN inside world/New, so the shutdown each check asks for
// happens only after the oracle is written (ShutdownWorld defers to a timer).
// rustyond runs each tN in its own process, which then runs world/Del and exits.

var/global/del_calls = 0

/world
	name = "worldshutdown probe"
	tick_lag = 1

/world/Del()
	del_calls++
	..()

// shutdown() with no address asks for a shutdown and the proc carries on.
/proc/t1()
	shutdown()
	return "after shutdown"

// del world is the same request.
/proc/t2()
	del world
	return "after del"

// Calling world.Del() directly runs the override at once.
/proc/t3()
	world.Del()
	return "del_calls=[del_calls]"

// shutdown() with an explicit null address.
/proc/t4()
	shutdown(null)
	return "after shutdown(null)"

// shutdown(null, 1).
/proc/t5()
	shutdown(null, 1)
	return "after shutdown(null, 1)"
