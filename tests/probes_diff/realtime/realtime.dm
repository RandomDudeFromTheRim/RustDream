// world.realtime: deciseconds since 2000-01-01 GMT, a number. The value moves
// with the clock, so the check only pins down its shape and rough size.
// (Comparing it with world.timeofday needs the local timezone: dd.exe's
// timeofday is local time.)
/world
	name = "Realtime Probe"
	tick_lag = 1

/proc/t1()
	var/r = world.realtime
	// 2026-01-01 is about 8.2e9 ds after the BYOND era; 2100 about 3.2e10.
	return "num=[isnum(r)]|after2026=[r > 8.2e9]|before2100=[r < 3.2e10]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_realtime.txt")
