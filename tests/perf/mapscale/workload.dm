#ifndef MAP_SIDE
#define MAP_SIDE 16
#endif

/world
	maxx = MAP_SIDE
	maxy = MAP_SIDE
	maxz = 1
	turf = /turf/ground

/turf/ground
	luminosity = 8
	var/a = 1
	var/b = 2
	var/c = 3
	var/d = 4
	var/e = 5
	var/f = 6
	var/g = 7
	var/h = 8

/proc/setup_bench()
	return world.maxx == MAP_SIDE && world.maxy == MAP_SIDE && locate(8,8,1) ? 100 : 0

/proc/tag_bench()
	var/datum/target = new
	target.tag = "target"
	var/check = 0
	for(var/i in 1 to 2000)
		check += locate("target") == target
	return check == 2000 ? 100 : 0

/proc/heap_bench()
	var/datum/target = new
	var/check = 0
	for(var/i in 1 to 1000)
		check += refcount(target) > 0
	return check == 1000 ? 100 : 0

/proc/view_bench()
	var/turf/center = locate(8,8,1)
	if(!center)
		return 0
	var/check = 0
	for(var/i in 1 to 500)
		var/list/L = view(3, center)
		check += L.len > 0
	return check == 500 ? 100 : 0
