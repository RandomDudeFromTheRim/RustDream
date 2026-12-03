var/global/allocation_argument_weak = ""
var/global/allocation_observed_pending_count = -1

/datum/allocation_argument

/proc/allocation_pending_count()
	var/datum/allocation_argument/argument = locate(allocation_argument_weak)
	return refcount(argument)

/datum/allocation_observer
	New()
		allocation_observed_pending_count = allocation_pending_count()

/datum/allocation_subject
	var/list/payload = list(new /datum/allocation_observer)
	var/constructor_count
	var/argument_count
	var/datum/allocation_argument/saved_argument
	New(datum/allocation_argument/argument)
		constructor_count = refcount(src)
		argument_count = refcount(argument)
		saved_argument = argument

/proc/allocation_argument()
	var/datum/allocation_argument/argument = new
	allocation_argument_weak = "\ref[argument]"
	return argument

/proc/t1()
	var/datum/allocation_argument/argument = allocation_argument()
	var/datum/allocation_subject/subject = new(argument)
	return "[subject.constructor_count]:[subject.argument_count]:[allocation_observed_pending_count]:[subject.payload.len]:[subject.saved_argument == argument]"

/proc/t2()
	var/datum/allocation_subject/subject = new(allocation_argument())
	return "[subject.constructor_count]:[subject.argument_count]:[allocation_observed_pending_count]:[subject.payload.len]:[istype(subject.saved_argument, /datum/allocation_argument)]"

/datum/allocation_deleted
	New()
		del(src)

/proc/t3()
	var/datum/allocation_deleted/subject = new
	return isnull(subject)

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]", "oracle_allocationroots.txt")
