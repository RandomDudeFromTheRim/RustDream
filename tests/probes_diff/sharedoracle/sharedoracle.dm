// The shared oracle writer (../_shared/oracle.dm): every /proc/tN is reported
// in order and gaps in the numbering are skipped (t3 is missing on purpose).
/world
	name = "sharedoracle probe"
	tick_lag = 1

/proc/t1()
	return "one"

/proc/t2()
	return 1 + 1

/proc/t4()
	return "after a gap"
