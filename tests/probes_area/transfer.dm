/area/source_area

/area/destination_area/New(list/area_registry)
	area_registry[type] = src

/turf/transfer_test

/world/New()
	var/list/area_registry = list()
	var/area/destination_area/destination = new(area_registry)
	var/turf/old = locate(1, 1, 1)
	var/turf/transfer_test/replacement = new(old)
	destination.contents += replacement
	var/level_before = world.maxz
	world.maxz = 2
	var/turf/new_level = locate(1, 1, 2)
	if(new_level)
		destination.contents += new_level
	var/result = "[area_registry[/area/destination_area] == destination]|[replacement.loc == destination]|[level_before]|[world.maxz]|[!isnull(new_level)]|[new_level?.loc == destination]"
	text2file("[result]\n", "result.txt")
