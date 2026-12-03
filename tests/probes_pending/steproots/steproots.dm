var/global/step_deleted = 0
var/global/step_weak = ""
var/global/step_alive = 0
var/global/step_count = 0

/obj/step_subject
	Del()
		step_deleted++
		return ..()

/turf/step_root/Cross(atom/movable/incoming)
	if(!istype(incoming, /obj/step_subject))
		return ..()
	step_weak = "\ref[incoming]"
	step_count = refcount(incoming)
	incoming.loc = null
	incoming = null
	var/datum/force = new
	refcount(force)
	step_alive = !isnull(locate(step_weak))
	return 1

/proc/run_step_root(mode)
	step_deleted = 0
	step_alive = 0
	step_weak = ""
	step_count = 0
	switch(mode)
		if(1)
			step(new /obj/step_subject(locate(3,3,1)), EAST)
		if(2)
			step_to(new /obj/step_subject(locate(3,3,1)), locate(4,3,1))
		if(3)
			step_away(new /obj/step_subject(locate(3,3,1)), locate(2,3,1))
		if(4)
			step_towards(new /obj/step_subject(locate(3,3,1)), locate(4,3,1))
		if(5)
			step_rand(new /obj/step_subject(locate(3,3,1)))
	var/obj/step_subject/remaining = locate(step_weak)
	var/result = "[step_alive]:[step_deleted]:[!isnull(remaining)]:[step_count]"
	del(remaining)
	return result

/proc/t1()
	return run_step_root(1)
/proc/t2()
	return run_step_root(2)
/proc/t3()
	return run_step_root(3)
/proc/t4()
	return run_step_root(4)
/proc/t5()
	return run_step_root(5)

/proc/step_location(direct)
	step_deleted = 0
	var/obj/step_subject/mover = new(locate(3,3,1))
	var/result
	if(direct)
		result = mover.Move(locate(4,3,1), EAST)
	else
		result = step(mover, EAST)
	var/location = mover.loc ? "[mover.x],[mover.y],[mover.z]" : "null"
	var/output = "[result]:[location]:[step_deleted]"
	del mover
	return output

/proc/t6()
	return step_location(0)
/proc/t7()
	return step_location(1)

/world/New()
	var/list/out = list()
	for(var/i in 1 to 7)
		out += "T[i]=[call("/proc/t[i]")()]"
	text2file(jointext(out, "\n"), "oracle_steproots.txt")
