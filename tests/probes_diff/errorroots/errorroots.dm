var/global/error_weak = ""
var/global/error_deleted = 0
var/global/error_seen = ""
var/global/error_user_seen = -1
var/global/error_argument_count = -1

/datum/error_subject
	var/marker = 0
	Del()
		error_deleted++
		return ..()

/datum/error_counter
	proc/operator+(datum/error_subject/right)
		return 0

/proc/error_subject()
	var/datum/error_subject/value = new
	error_weak = "\ref[value]"
	return value

/world/Error(exception/E, datum/e_src)
	error_argument_count = refcount(E)
	var/datum/force = new
	var/forced = refcount(force)
	var/datum/error_subject/subject = locate(error_weak)
	error_seen = "[istype(subject, /datum/error_subject)]:[refcount(subject)]:[error_deleted]"
	error_user_seen = !isnull(usr)
	return forced

/proc/fail_scratch()
	var/datum/error_counter/left = new
	var/datum/error_subject/right = error_subject()
	var/ignored = left + right
	right = null
	var/datum/error_subject/missing
	return missing.marker

/proc/fail_argument(datum/error_subject/argument)
	var/zero = 0
	return 10 / zero

/proc/fail_cache(datum/error_subject/argument)
	argument.marker = 1
	argument = null
	var/zero = 0
	return 10 / zero

/proc/fail_numeric()
	var/zero = 0
	return 10 / zero

/proc/consume_error_arguments(first, second)
	return

/proc/fail_stack()
	consume_error_arguments(error_subject(), fail_numeric())

/proc/fail_user()
	usr = new /mob
	return fail_numeric()

/proc/t1()
	error_deleted = 0
	fail_scratch()
	return "[error_seen]:[error_deleted]"

/proc/t2()
	error_deleted = 0
	fail_argument(error_subject())
	return "[error_seen]:[error_deleted]"

/proc/t3()
	error_deleted = 0
	fail_cache(error_subject())
	return "[error_seen]:[error_deleted]"

/proc/t4()
	error_deleted = 0
	fail_stack()
	return "[error_seen]:[error_deleted]"

/proc/t5()
	fail_user()
	return error_user_seen

/proc/t6()
	error_deleted = 0
	var/datum/error_subject/value = error_subject()
	spawn(-1)
		value = null
		fail_numeric()
	return "[error_seen]:[!isnull(value)]"

/proc/t7()
	fail_numeric()
	return error_argument_count

/proc/fail_thrown_subject()
	throw error_subject()

/proc/t8()
	error_deleted = 0
	fail_thrown_subject()
	return "[error_argument_count]:[error_seen]:[error_deleted]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]", "oracle_errorroots.txt")
