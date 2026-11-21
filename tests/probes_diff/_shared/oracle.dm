// Shared oracle writer for differential probes (tools/scripts/new_probe.py).
//
// A probe's .dme does `#define PROBE "<name>"`, includes its own .dm, then this
// file. On dd.exe, /world/New calls /proc/t1, /proc/t2, ... in order and writes
// `T<n>=<result>` lines to oracle_<name>.txt, so adding a check is just adding
// a `tN` proc: there is no list of labels to keep in sync. Up to eight missing
// numbers in a row are skipped, so gaps are fine. The harness runs each tN on
// rustyond itself; this world/New only matters to dd.exe.
//
// A probe that needs its own /world/New (setup before the checks, sleeping
// checks) writes its oracle by hand instead of including this file.

/world/New()
	..()
	var/list/out = list()
	var/missing = 0
	for (var/i = 1; missing < 8; i++)
		var/path = text2path("/proc/t[i]")
		if (!path)
			missing++
			continue
		missing = 0
		out += "T[i]=[call(path)()]"
	text2file(jointext(out, "\n"), "oracle_[PROBE].txt")
