// Regression for the DM rule that a type's second definition of a proc has the
// first one as `..()`'s parent (DM reference: /proc/..). Voidcrew's small
// /client/New override depends on this to reach TG's full definition. The
// second definition is the one dispatched; both log, so a runtime that skips
// the earlier definition is visible in the world log.
/world
	name = "Live Test ClientNew Duplicate"
	mob = /mob/player
	maxx = 5
	maxy = 5
	maxz = 1

/turf
/mob/player

/proc/cn(t)
	world.log << "CN: [t]"

/proc/mobinfo(mob/M)
	if (!M)
		return "null"
	return "[M.type] key=[M.key ? "set" : "none"] client=[M.client ? "yes" : "no"] loc=[M.loc ? "turf" : "null"]"

/world/New()
	..()
	spawn(1)
		report()

/proc/report()
	sleep(10)
	var/list/rows = list()
	for (var/client/C)
		rows += "client mob=[mobinfo(C.mob)]"
	for (var/mob/M in world)
		if (M.key)
			rows += "keyed [mobinfo(M)]"
	cn("settled [jointext(rows, "; ")]")
	cn("done")

/client/New()
	cn("first before mob=[mobinfo(mob)]")
	var/r = ..()
	cn("first after ret=[mobinfo(r)] mob=[mobinfo(mob)]")
	return r

/client/New()
	cn("second before mob=[mobinfo(mob)]")
	var/r = ..()
	cn("second after ret=[mobinfo(r)] mob=[mobinfo(mob)]")
	return r

/mob/Login()
	cn("Login [type]")
	..()
	cn("after Login [mobinfo(src)]")
