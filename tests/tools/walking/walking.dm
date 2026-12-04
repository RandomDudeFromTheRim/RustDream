/world
	name = "Automatic walking parity"
	sleep_offline = FALSE
	maxx = 20
	maxy = 20
	maxz = 2

var/global/walk_start_time = 0
var/global/list/walk_events
var/global/walk_mode

/obj/walk_probe
	name = "walker"
	var/move_calls = 0
	Move(newloc, direction)
		if(walk_mode == "sleep")
			sleep(2)
		if(walk_mode == "error" && !move_calls)
			move_calls++
			var/obj/missing
			return missing.name
		var/list/entry = list(world.time - walk_start_time, direction, usr == src, args.len, isnull(usr), "[usr]", ismob(usr), usr == world, name, refcount(src))
		. = ..()
		entry += list(., x, y)
		walk_events += list(entry)
		move_calls++
		if(move_calls == 1 && walk_mode == "replace_inside")
			walk(src, NORTH, 2)
		if(walk_mode == "cancel_inside")
			walk(src, 0)

/mob/walk_probe
	name = "walker"
	Move(newloc, direction)
		var/list/entry = list(world.time - walk_start_time, direction, usr == src, args.len, isnull(usr), "[usr]", ismob(usr), usr == world, name, refcount(src))
		. = ..()
		entry += list(., x, y)
		walk_events += list(entry)

/proc/walk_case(lag, tick_lag, mode = "plain")
	world.tick_lag = tick_lag
	sleep(world.tick_lag)
	walk_start_time = world.time
	walk_events = list()
	walk_mode = mode
	var/atom/movable/mover
	if(mode == "mob")
		mover = new /mob/walk_probe(locate(2, 2, 1))
	else
		mover = new /obj/walk_probe(locate(2, 2, 1))
	var/obj/barrier
	if(mode == "blocked")
		mover.density = TRUE
		barrier = new(locate(3, 2, 1))
		barrier.density = TRUE
	var/list/positions = list()
	walk(mover, EAST, lag)
	for(var/tick in 1 to 8)
		sleep(world.tick_lag)
		positions += mover ? "[mover.x],[mover.y]" : "deleted"
		if(mode == "replace" && tick == 2)
			walk(mover, NORTH, 3)
		if(mode == "replace_zero" && tick == 2)
			walk(mover, NORTH, 0)
		if(mode == "replace_equal" && tick == 2)
			walk(mover, NORTH, 2)
		if(mode == "replace_past" && tick == 2)
			walk(mover, NORTH, 1)
		if(mode == "delete" && tick == 3)
			del(mover)
		if(mode == "cancel" && tick == 3)
			walk(mover, 0)
		if(mode == "blocked" && tick == 3)
			barrier.density = FALSE
	walk(mover, 0)
	if(mode == "sleep")
		sleep(3)
	var/list/result = list("positions" = positions, "moves" = walk_events)
	del(mover)
	del(barrier)
	return result

/proc/constant_walk(obj/mover)
	walk(mover, EAST, 2)

/proc/walk_ownership()
	world.tick_lag = 1
	sleep(1)
	var/obj/mover = new /obj/walk_probe
	var/before = refcount(mover)
	walk(mover, EAST, 4)
	var/during = refcount(mover)
	var/reference = "\ref[mover]"
	mover = null
	sleep(1)
	var/retained = !isnull(locate(reference))
	walk(locate(reference), 0)
	sleep(1)
	return list(before, during, retained, isnull(locate(reference)))

/proc/walk_slot_order()
	world.tick_lag = 1
	sleep(1)
	walk_mode = "slot_order"
	walk_start_time = world.time
	walk_events = list()
	var/obj/walk_probe/a = new(locate(2, 2, 1))
	var/obj/walk_probe/b = new(locate(2, 3, 1))
	var/obj/walk_probe/c = new(locate(2, 4, 1))
	a.name = "a"
	b.name = "b"
	c.name = "c"
	walk(a, EAST, 1)
	walk(b, EAST, 1)
	walk(c, EAST, 1)
	sleep(1)
	walk(b, 0)
	walk(a, 0)
	var/obj/walk_probe/d = new(locate(2, 5, 1))
	var/obj/walk_probe/e = new(locate(2, 6, 1))
	d.name = "d"
	e.name = "e"
	walk(d, EAST, 1)
	walk(e, EAST, 1)
	sleep(1)
	for(var/obj/mover in list(a, b, c, d, e))
		walk(mover, 0)
		del(mover)
	return walk_events

/proc/walk_target_case(mode)
	world.tick_lag = 1
	sleep(1)
	walk_mode = "target"
	walk_start_time = world.time
	walk_events = list()
	var/atom/movable/mover
	if(mode == "mob")
		mover = new /mob/walk_probe(locate(2, 2, 1))
	else
		mover = new /obj/walk_probe(locate(2, 2, 1))
	var/atom/movable/target = new /obj(locate(6, 6, 1))
	var/obj/carrier
	var/obj/barrier
	if(mode == "pause")
		target.loc = mover.loc
	if(mode == "offmap")
		target.loc = null
	if(mode == "cross_z")
		target.loc = locate(6, 6, 2)
	if(mode == "contained")
		carrier = new(locate(6, 6, 1))
		target.loc = carrier
	if(mode == "turf")
		del(target)
		target = locate(6, 6, 1)
	if(mode == "area")
		del(target)
		var/turf/tile = locate(6, 6, 1)
		target = tile.loc
	if(mode == "invalid")
		del(target)
		target = list()
	if(mode == "blocked")
		mover.density = TRUE
		barrier = new(locate(3, 3, 1))
		barrier.density = TRUE
	if(mode == "from_direction")
		walk(mover, EAST, 4)
		sleep(2)
	var/lag = mode == "delete" ? 4 : 1
	walk_towards(mover, target, lag)
	var/list/positions = list()
	var/list/initial = list(refcount(mover), refcount(target))
	for(var/tick in 1 to 8)
		sleep(1)
		positions += list(list(mover.x, mover.y, refcount(mover), refcount(target)))
		if(tick == 3)
			if(mode == "pause" || mode == "offmap")
				target.loc = locate(6, 6, 1)
			if(mode == "contained")
				carrier.loc = locate(2, 8, 1)
			if(mode == "delete")
				del(target)
				positions += list(list("deleted", refcount(mover)))
			if(mode == "to_direction")
				walk(mover, NORTH, 2)
			if(mode == "replace_target")
				target = new /obj(locate(2, 8, 1))
				walk_towards(mover, target, 2)
			if(mode == "blocked")
				barrier.density = FALSE
	walk(mover, 0)
	var/list/result = list("initial" = initial, "positions" = positions, "moves" = walk_events)
	del(mover)
	if(isobj(target))
		del(target)
	del(carrier)
	del(barrier)
	return result

/proc/walk_target_ownership()
	world.tick_lag = 1
	sleep(1)
	var/obj/mover = new
	var/obj/target = new
	var/list/before = list(refcount(mover), refcount(target))
	walk_towards(mover, target, 1)
	var/list/during = list(refcount(mover), refcount(target))
	var/reference = "\ref[target]"
	target = null
	sleep(1)
	var/retained = !isnull(locate(reference))
	walk(mover, NORTH, 1)
	sleep(1)
	var/released = isnull(locate(reference))
	walk(mover, 0)
	del(mover)
	return list("before" = before, "during" = during, "retained" = retained, "released" = released)

/proc/walk_target_suite()
	var/list/results = list()
	for(var/mode in list("plain", "pause", "offmap", "cross_z", "contained", "turf", "area", "invalid", "mob", "blocked", "delete", "from_direction", "to_direction", "replace_target"))
		results["towards_[mode]"] = walk_target_case(mode)
	results["towards_ownership"] = walk_target_ownership()
	return results

/world/New()
	..()
	if(world.params == "towards_only=1")
		text2file(json_encode(walk_target_suite()), "walking.json")
		del(world)
		return
	var/list/results = list()
	for(var/tick_lag in list(0.5, 1, 2))
		for(var/lag in list(0, 0.5, 1, 1.5, 2, -1))
			results["tick_lag=[tick_lag],lag=[lag]"] = walk_case(lag, tick_lag)
	results["replacement"] = walk_case(4, 1, "replace")
	results["replacement_from_zero"] = walk_case(0, 1, "replace")
	results["cancellation"] = walk_case(1, 1, "cancel")
	results["blocked"] = walk_case(1, 1, "blocked")
	for(var/mode in list("replace_zero", "replace_equal", "replace_past", "replace_inside", "cancel_inside", "delete", "mob"))
		results[mode] = walk_case(4, 1, mode)
	results["sleeping_move"] = walk_case(1, 1, "sleep")
	results["failing_move"] = walk_case(1, 1, "error")
	results["ownership"] = walk_ownership()
	results["slot_order"] = walk_slot_order()
	var/list/target_results = walk_target_suite()
	for(var/label in target_results)
		results[label] = target_results[label]
	text2file(json_encode(results), "walking.json")
	del(world)
