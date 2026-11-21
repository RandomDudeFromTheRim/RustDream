// world.loop_checks = 0: no recursion limit at the 200 frames dd.exe allows otherwise
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "loopchecksoff probe"
	tick_lag = 1
	loop_checks = 0

var/global/maxdepth = 0

/proc/recurse(n, limit)
	maxdepth = n
	if (n < limit)
		recurse(n + 1, limit)

/proc/t1()
	maxdepth = 0
	try
		recurse(1, 500)
	catch (var/exception/e)
		return "caught:[e.name]"
	return maxdepth
