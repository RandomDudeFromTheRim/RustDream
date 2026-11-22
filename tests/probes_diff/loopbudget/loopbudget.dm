// loop budget: infinite-loop switch to background, park and resume
// A proc that takes 0x100000 loop back-jumps without `set background` gets
// dd.exe's "Infinite loop suspected" warning, becomes a background proc and
// parks once; events already due this tick (a spawn(0)) run before it resumes.
// Our --exec driver runs t1/t3/t4/t5 as step sequences (run_diff.ps1 $seqSpecs).

/world
	name = "loopbudget probe"
	tick_lag = 1

var/global/g = 0
var/global/out = ""

/proc/peek(tag)
	out += "[tag]=[g];"

/proc/spin(n)
	for (g = 0; g < n; g++)
		;
	return g

// A foreground spin past the budget: the spawn(0) sees where it parked.
/proc/lb_go()
	out = ""
	spawn(0) peek("s0")
	var/r = spin(1100000)
	out += "done=[r];"

/proc/lb_get()
	return out

/proc/t1()
	lb_go()
	return lb_get()

// Under the budget nothing parks: the spawn(0) runs after the caller returns.
/proc/t2()
	out = ""
	spawn(0) peek("s0")
	var/r = spin(1000)
	out += "done=[r];"
	return out

// A while loop parks the same way, and its caller gets the return value.
/proc/wspin()
	var/i = 0
	while (i < 2000000)
		i++
	return i

// Its own global: t2's spawn(0) is still due when t3 starts on dd.exe.
var/global/wout = ""

/proc/w_go()
	wout = ""
	spawn(0) wout += "s0;"
	wout += "r=[wspin()];"

/proc/w_get()
	return wout

/proc/t3()
	w_go()
	return w_get()

// `set background` from the start: finishes with the right result.
/proc/bgspin()
	set background = 1
	var/i = 0
	while (i < 300000)
		i++
	return i

/proc/b_go()
	out = "b=[bgspin()]"

/proc/t4()
	b_go()
	return lb_get()

// A background loop that runs for a second or two of wall time: does
// world.time move while it spins (the proc gives the tick back when its slice
// runs out)? 20 because rustyond's timeofday moves in whole seconds.
var/global/bw = ""

/proc/bwait()
	set background = 1
	var/start = world.time
	var/until = world.timeofday + 20
	while (world.timeofday < until)
		;
	return world.time > start

/proc/bw_go()
	bw = "advanced=[bwait()]"

/proc/bw_get()
	return bw

/proc/t5()
	bw_go()
	return bw_get()
