// Duplicate world-proc declarations: `/world/proc/Foo()` and `/world/Foo()` are
// the same proc, and dd.exe dispatches to the last definition in the DMB. This
// covers both declaration orders, plus TG's shape where a class-default list is
// assigned from a world proc result and read later.

/world
	name = "worldprocdup probe"
	tick_lag = 1
	maxx = 4
	maxy = 4
	maxz = 1

/world/proc/First()
	return null

/world/First()
	return list("first")

/world/Second()
	return list("second")

/world/proc/Second()
	return null

/datum/revinfo
	var/list/entries = list()

/datum/revinfo/proc/load()
	entries = world.First()

/datum/revinfo/proc/summary(header = TRUE)
	if (!entries.len)
		return ""
	return "[header]:[entries.len]"

/proc/t1()
	return world.First() ? world.First().len : -1

/proc/t2()
	return world.Second() ? world.Second().len : -1

/proc/t3()
	var/datum/revinfo/R = new
	R.load()
	return R.summary()

/proc/t4()
	var/datum/revinfo/G = new
	G.load()
	var/datum/revinfo/H = new
	H.load()
	return "G=[G.summary(FALSE)],H=[H.summary(TRUE)]"

/proc/t5()
	var/datum/revinfo/R = new
	R.load()
	var/list/tmp = list(R)
	tmp.Cut()
	return R.entries.len

/proc/t6()
	var/list/L = world.First()
	return "tag=[islist(L)],len=[L ? L.len : -1]"
