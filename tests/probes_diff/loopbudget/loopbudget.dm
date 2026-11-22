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

// A `set background` loop gives the tick back: dd.exe checks the wall clock every
// 10 back-jumps and parks the proc once its 50 ms slice has run out (byond-re
// interp notes: JmpLoop, Interp_PushProcFrame). 3,000,000 iterations take well over
// 50 ms on either engine (more under load, never less), so the spawn(0) queued
// before the loop always runs while it is unfinished, and the loop still ends with
// the full count. No clock value is compared (an earlier version compared
// world.time before and after a 2 s timeofday spin, and dd.exe's answer varied).
var/global/bw = ""
var/global/bwg = 0
var/global/bw_seen = -1

/proc/bwait()
	set background = 1
	for (bwg = 0; bwg < 3000000; bwg++)
		;
	return bwg

/proc/bw_go()
	bw = ""
	bw_seen = -1
	spawn(0)
		bw_seen = bwg
	var/r = bwait()
	bw = "done=[r] spawn_ran_early=[bw_seen >= 0 && bw_seen < r]"

/proc/bw_get()
	if(!bw)
		return "pending=[bwg]"
	return bw

/proc/t5()
	bw_go()
	return bw_get()
