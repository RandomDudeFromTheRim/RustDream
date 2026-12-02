var/global/cache_deleted = 0

/datum/cache_subject
	var/marker = 17
	Del()
		cache_deleted++
		return ..()

/proc/cache_subject()
	return new /datum/cache_subject

/proc/cache_hold(datum/cache_subject/subject)
	var/weak = "\ref[subject]"
	subject.marker = 23
	subject = null
	var/datum/force = new
	refcount(force)
	return "[istype(locate(weak), /datum/cache_subject)]:[cache_deleted]"

/proc/t1()
	cache_deleted = 0
	var/held = cache_hold(cache_subject())
	var/datum/force = new
	refcount(force)
	return "[held]:[cache_deleted]"

/proc/cache_replace(datum/cache_subject/first, datum/cache_subject/second)
	var/weak_first = "\ref[first]"
	var/weak_second = "\ref[second]"
	first.marker = 23
	first = null
	second.marker = 42
	second = null
	var/datum/force = new
	refcount(force)
	return "[!istype(locate(weak_first), /datum/cache_subject)]:[istype(locate(weak_second), /datum/cache_subject)]:[cache_deleted]"

/proc/t2()
	cache_deleted = 0
	var/held = cache_replace(cache_subject(), cache_subject())
	var/datum/force = new
	refcount(force)
	return "[held]:[cache_deleted]"

/proc/cache_key_hold(datum/cache_subject/subject)
	var/weak = "\ref[subject]"
	var/list/holder = list()
	holder[subject] += 1
	holder.Cut()
	subject = null
	var/datum/force = new
	refcount(force)
	var/datum/cache_subject/remaining = locate(weak)
	return "[istype(remaining, /datum/cache_subject)]:[refcount(remaining)]"

/proc/t3()
	return cache_key_hold(cache_subject())

var/global/cache_sleep_observation = ""

/proc/cache_sleep_start()
	cache_deleted = 0
	var/datum/cache_subject/subject = cache_subject()
	var/weak = "\ref[subject]"
	subject.marker = 19
	subject = null
	sleep(1)
	var/datum/force = new
	refcount(force)
	cache_sleep_observation = "[istype(locate(weak), /datum/cache_subject)]:[cache_deleted]"
	return ""

/proc/cache_sleep_tick()
	return ""

/proc/t4()
	return "[cache_sleep_observation]:[cache_deleted]"

var/global/datum/cache_receiver/cache_receiver
var/global/cache_boundary_weak = ""
var/global/cache_boundary_log = ""

/datum/cache_receiver
	var/value = "before"

/datum/cache_value

/datum/cache_observer
	var/marker = 0
	Del()
		var/datum/cache_value/assigned = locate(cache_boundary_weak)
		cache_boundary_log = "[cache_receiver.value]:[istype(assigned, /datum/cache_value)]:[refcount(assigned)]"
		cache_receiver.value = "changed"
		return ..()

/proc/cache_value()
	var/datum/cache_value/value = new
	cache_boundary_weak = "\ref[value]"
	return value

/proc/t5()
	cache_receiver = new
	var/datum/cache_observer/old = new
	old.marker = 1
	old = null
	cache_receiver.value = cache_value()
	return "[cache_boundary_log]:[istype(cache_receiver.value, /datum/cache_value)]"

/proc/t6()
	cache_receiver = new
	var/datum/cache_observer/old = new
	old.marker = 1
	old = null
	var/datum/cache_value/assigned = (cache_receiver.value = cache_value())
	return "[cache_boundary_log]:[assigned == cache_receiver.value]"

/proc/t7()
	cache_receiver = new
	cache_boundary_weak = "no-such-cache-boundary-value"
	var/datum/cache_observer/old = new
	old.marker = 1
	old = null
	var/read = cache_receiver.value
	return "[cache_boundary_log]:[read]"

/world/New()
	var/list/out = list("T1=[t1()]", "T2=[t2()]", "T3=[t3()]")
	cache_sleep_start()
	out += "T4=[t4()]"
	out += "T5=[t5()]"
	out += "T6=[t6()]"
	out += "T7=[t7()]"
	text2file(jointext(out, "\n"), "oracle_cacheroots.txt")
