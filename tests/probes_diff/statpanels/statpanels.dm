// stat()/statpanel() with no client: return values, stack effects and the
// usr checks. Headless dd.exe has no client, so these run with usr null, a
// non-mob, or a mob without a client; the panel contents need a connected
// client (tests/live, docs/NETWORK-TODO.md).
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "statpanels probe"
	tick_lag = 1

/mob/probe
	var/stat_calls = 0

/mob/probe/Stat()
	stat_calls++
	stat("calls", stat_calls)
	statpanel("Other")
	stat(null, list(1, 2))
	return "stat-ret"


// statpanel(P) pushes nothing: the result comes from the test flag.
/proc/t1()
	usr = new /mob/probe
	var/x = statpanel("a")
	return "[x]"

/proc/t2()
	usr = new /mob/probe
	if (statpanel("a"))
		return "yes"
	return "no"

// The three-value form pops all three.
/proc/t3()
	usr = new /mob/probe
	statpanel("a", "b", "c")
	var/y = 5
	return "ok [y]"

/proc/t4()
	usr = new /mob/probe
	stat("a", "b")
	stat("only-name")
	return "ok"

/proc/t5()
	usr = new /mob/probe
	stat(list(1, 2))
	stat(null, list("k" = 1))
	return "ok"

// A mob's Stat() called directly with a clientless usr runs to the end.
/proc/t6()
	usr = new /mob/probe
	var/mob/probe/m = new
	var/r = m.Stat()
	return "[r] [m.stat_calls]"

/proc/t7()
	usr = new /mob/probe
	statpanel("a", "b")
	return "ok"

/proc/t8()
	usr = new /mob/probe
	var/list/L = list(1, statpanel("a"), 2)
	return jointext(L, ",")

/proc/t9()
	usr = new /mob/probe
	var/a = statpanel("x")
	stat("k", "v")
	return "[a]"

/proc/t10()
	var/mob/m = new
	return "[m.Stat()]"

/proc/t11()
	usr = new /mob/probe
	return "[!statpanel("a")] [statpanel("a") ? 1 : 0]"

// usr null: "bad usr".
/proc/t12()
	usr = null
	stat("a", "b")
	return "unreached"

// usr not a mob: "bad usr".
/proc/t13()
	usr = new /obj
	statpanel("a")
	return "unreached"

/proc/t14()
	usr = new /obj
	statpanel("a", "b", "c")
	return "unreached"

// Without a usr, a Stat() call stops at its first stat().
/proc/t15()
	usr = null
	var/mob/probe/m = new
	var/r = m.Stat()
	return "[r] [m.stat_calls]"
