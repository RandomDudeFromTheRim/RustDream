// Area coordinates are derived from the first turf bound to the area, not
// stored when the area is created. TG relies on this for dynamically created
// station areas in SSmapping/generate_station_area_list().

/world
	name = "area z probe"
	tick_lag = 1
	maxx = 3
	maxy = 3
	maxz = 1

/area/dyn

/proc/t1()
	var/area/dyn/A = new
	var/turf/T = locate(2,2,1)
	A.contents += T
	return "[A.x],[A.y],[A.z]"

/proc/t2()
	var/area/dyn/A = new
	A.contents += locate(2,2,1)
	A.contents += locate(1,1,1)
	return "[A.x],[A.y],[A.z]"

/proc/t3()
	var/area/dyn/A = new
	var/turf/first = locate(1,1,1)
	var/turf/second = locate(2,2,1)
	A.contents += second
	A.contents += first
	A.contents -= first
	return "[A.x],[A.y],[A.z]"

/world/New()
	..()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\n", "oracle_areaz.txt")
	world.log << "AREAZ_DONE"
