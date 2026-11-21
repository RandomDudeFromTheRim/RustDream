// Shrinking world.maxx/maxy removes the turfs past the new edge. What happens
// to the turf objects and to the movables standing on them.
/world
	name = "World Shrink Probe"
	tick_lag = 1
	maxx = 10
	maxy = 4
	maxz = 1

/obj/marker
/obj/marker/Del()
	world.log << "marker Del"
	..()

/proc/t1()
	var/turf/T = locate(10, 1, 1)
	var/obj/marker/O = new(T)
	var/mob/M = new(locate(9, 2, 1))
	world.maxx = 5
	var/turf/after = locate(10, 1, 1)
	var/area/A = locate(/area)
	var/truth = O ? 1 : 0
	var/mtruth = M ? 1 : 0
	return "truth=[truth]|mtruth=[mtruth]|maxx=[world.maxx]|O=[isnull(O) ? "gone" : "here"]|Oloc=[O ? (isnull(O.loc) ? "null" : "set") : "-"]|Ox=[O ? O.x : "-"]|M=[isnull(M) ? "gone" : "here"]|Mloc=[M ? (isnull(M.loc) ? "null" : "set") : "-"]|T=[isnull(T) ? "gone" : "here"]|locate=[isnull(after) ? "null" : "turf"]|turfs=[A.contents.len]"

/proc/t2()
	// The harness runs each check in a fresh world on rustyond but in sequence
	// on dd.exe, so repeat t1's shrink (a no-op on dd.exe) to start equal.
	world.maxx = 5
	world.maxy = 2
	var/count = 0
	for (var/turf/T in world)
		count++
	var/area/A = locate(/area)
	var/obj/O = new
	var/obj/D = new
	del(D)
	return "maxy=[world.maxy]|turfs=[count]|area=[A.contents.len]|top=[isnull(locate(1, 3, 1))]|deltruth=[D ? 1 : 0]|delnull=[isnull(D)]|live=[O ? 1 : 0]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_worldshrink.txt")
