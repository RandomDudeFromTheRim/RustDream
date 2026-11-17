/turf/open/floor/plating/rustyond_map_audit
	var/audit_setting = 0

/obj/effect/rustyond_map_audit
	var/audit_setting = 0

/proc/rustyond_map_row(list/row)
	text2file("[json_encode(row)]\n", "rustyond-map-audit.jsonl")

/datum/parsed_map/proc/rustyond_map_cache(list/cache)
	if(!cache)
		rustyond_map_row(list("stage" = "cache", "error" = "null cache"))
		return
	var/first_model = TRUE
	var/list/keys = list()
	for(var/key in grid_models)
		keys += key
	rustyond_map_row(list("stage" = "cache", "models" = grid_models.len, "sets" = gridSets.len, "cached" = cache.len, "keys" = keys))
	for(var/key in cache)
		var/list/model = cache[key]
		if(!islist(model))
			continue
		var/list/members = model[1]
		var/list/attributes = model[2]
		var/has_port = FALSE
		for(var/member in members)
			if(ispath(member, /obj/docking_port/mobile))
				has_port = TRUE
		if(first_model || has_port)
			var/list/paths = list()
			var/list/edits = list()
			for(var/i = 1 to members.len)
				paths += "[members[i]]"
				edits += list(attributes[i])
			rustyond_map_row(list("stage" = "model", "key" = key, "members" = paths, "edits" = edits, "port" = has_port))
		first_model = FALSE

/proc/rustyond_audit_load(path, x, y, z)
	rustyond_map_row(list("stage" = "begin", "path" = path))
	var/datum/parsed_map/map = new(file(path))
	var/loaded = map.load(x, y, z, place_on_top = TRUE)
	var/list/bounds = map.bounds
	if(!bounds)
		rustyond_map_row(list("stage" = "result", "loaded" = loaded, "error" = "null bounds"))
		return
	var/list/types = list()
	for(var/turf/T in block(bounds[MAP_MINX], bounds[MAP_MINY], bounds[MAP_MINZ], bounds[MAP_MAXX], bounds[MAP_MAXY], bounds[MAP_MAXZ]))
		var/area/A = T.loc
		var/list/bases = list()
		if(islist(T.baseturfs))
			for(var/base in T.baseturfs)
				bases += "[base]"
		else
			bases += "[T.baseturfs]"
		var/audit_setting
		if(istype(T, /turf/open/floor/plating/rustyond_map_audit))
			var/turf/open/floor/plating/rustyond_map_audit/test_tile = T
			audit_setting = test_tile.audit_setting
		rustyond_map_row(list("stage" = "tile", "x" = T.x, "y" = T.y, "z" = T.z, "type" = "[T.type]", "area" = "[A?.type]", "bases" = bases, "audit_setting" = audit_setting))
		for(var/obj/O in T)
			var/key = "[O.type]"
			types[key]++
			if(istype(O, /obj/docking_port/mobile))
				var/obj/docking_port/mobile/port = O
				rustyond_map_row(list("stage" = "port", "type" = key, "x" = T.x, "y" = T.y, "z" = T.z, "dir" = port.dir, "width" = port.width, "height" = port.height))
	rustyond_map_row(list("stage" = "result", "loaded" = loaded, "bounds" = bounds, "objects" = types))

/world/New()
	rustyond_map_row(list("stage" = "start"))
	SSmapping.InitializeDefaultZLevels()
	SSmapping.add_new_zlevel("Map audit", list(ZTRAIT_RESERVED = TRUE), contain_turfs = FALSE)
	rustyond_audit_load("_rustyond_map_audit/tiny.dmm", 2, 2, world.maxz)
	rustyond_audit_load("_maps/voidcrew/ships/ship_nanobead.dmm", 32, 32, world.maxz)
	rustyond_map_row(list("stage" = "done"))
