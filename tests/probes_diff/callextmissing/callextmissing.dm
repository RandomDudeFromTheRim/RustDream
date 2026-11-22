// call_ext of a function a library does not export: the error text is the
// system message for ERROR_PROC_NOT_FOUND (127) as FormatMessage gives it,
// trailing line break included. Each /proc/tN is one check.

/world
	name = "callextmissing probe"
	tick_lag = 1

/proc/t1()
	try
		call_ext("kernel32.dll", "rustyond_no_such_function")()
	catch(var/exception/E)
		var/n = length(E.name)
		return "[copytext(E.name, 1, n - 1)]|[n]|[text2ascii(E.name, n - 1)]|[text2ascii(E.name, n)]"
	return "no error"
