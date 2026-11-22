// istype(x) with one argument checks against the declared type of a typed proc argument
// (ported from byond-re tests/istype-implicit-null).
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "implicitistype probe"
	tick_lag = 1

/proc/implicit_list(list/L)
	return istype(L)

// null is not a /list
/proc/t1()
	return "[implicit_list(null)]"

// a real list is
/proc/t2()
	return "[implicit_list(list(1))]"

// text passed through a list/L argument is not
/proc/t3()
	return "[implicit_list("x")]"
