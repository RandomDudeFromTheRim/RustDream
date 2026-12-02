var/global/callback_count = 0
var/global/callback_alive = 0

/obj/callback_subject
	var/marker = 17

/proc/callback_subject()
	return new /obj/callback_subject(locate(1,1,1))

/turf/callback_root/Cross(atom/movable/incoming)
	if(!istype(incoming, /obj/callback_subject))
		return ..()
	var/weak = "\ref[incoming]"
	callback_count = refcount(incoming)
	incoming.loc = null
	incoming = null
	var/datum/force = new
	refcount(force)
	callback_alive = istype(locate(weak), /obj/callback_subject)
	return 1

/turf/callback_root/Uncross(atom/movable/incoming)
	if(!istype(incoming, /obj/callback_subject))
		return ..()
	var/weak = "\ref[incoming]"
	callback_count = refcount(incoming)
	incoming.loc = null
	incoming = null
	var/datum/force = new
	refcount(force)
	callback_alive = istype(locate(weak), /obj/callback_subject)
	return 1

/proc/t1()
	callback_count = 0
	callback_alive = 0
	var/obj/callback_subject/mover = new(locate(1,1,1))
	var/turf/destination = locate(2,1,1)
	destination.Enter(mover)
	return "[callback_count]:[callback_alive]"

/proc/t2()
	callback_count = 0
	callback_alive = 0
	var/obj/callback_subject/mover = new(locate(1,1,1))
	var/turf/origin = locate(1,1,1)
	origin.Exit(mover)
	return "[callback_count]:[callback_alive]"

/proc/t3()
	callback_count = 0
	callback_alive = 0
	var/turf/destination = locate(2,1,1)
	destination.Enter(callback_subject())
	return "[callback_count]:[callback_alive]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]", "oracle_callbackroots.txt")
