/datum/scratch_subject

/datum/scratch_counter
	proc/operator+(datum/scratch_subject/right)
		return "[refcount(src)],[refcount(right)]"
	proc/operator%(datum/scratch_subject/right)
		return "[refcount(src)],[refcount(right)]"
	proc/operator**(datum/scratch_subject/right)
		return "[refcount(src)],[refcount(right)]"

/proc/t1()
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/during = left + right
	return "[during]:[refcount(right)]"

/proc/t2()
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/during = left % right
	var/number = 5
	var/modulo = number % 2
	var/power = number ** 2
	return "[during]:[refcount(right)]:[modulo]:[power]"

/proc/t3()
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/during = left ** right
	var/number = 5
	number <<= 1
	number %= 3
	return "[during]:[refcount(right)]:[number]"

/proc/t4()
	var/datum/scratch_subject/right = new
	var/bound = null
	bound += right
	return "[refcount(right)]:[bound == right]"

/proc/t5()
	var/datum/scratch_subject/right = new
	var/list/holder = list()
	holder += right
	var/before = refcount(right)
	holder.Cut()
	return "[before]:[refcount(right)]"

/proc/t6()
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/ignored = left + right
	try
		var/datum/missing
		ignored = missing.type
	catch
		return refcount(right)

/proc/t7()
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/ignored = left + right
	try
		throw right
	catch(var/datum/scratch_subject/caught)
		return "[refcount(right)]:[caught == right]:[ignored]"

/proc/scratch_nested(datum/scratch_subject/right)
	var/datum/scratch_counter/left = new
	var/ignored = left + right
	return "[ignored]:[refcount(right)]"

/proc/t8()
	var/datum/scratch_subject/right = new
	var/during = scratch_nested(right)
	return "[during]:[refcount(right)]"

var/global/scratch_sleep_observation = -1

/proc/scratch_sleep_start()
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/weak = "\ref[right]"
	var/ignored = left + right
	right = null
	sleep(1)
	scratch_sleep_observation = istype(locate(weak), /datum/scratch_subject)
	return ignored

/proc/scratch_sleep_tick()
	return ""

/proc/t9()
	return scratch_sleep_observation

var/global/scratch_resleep_observation = -1

/proc/scratch_sleep_again()
	sleep(1)
	var/datum/scratch_counter/left = new
	var/datum/scratch_subject/right = new
	var/weak = "\ref[right]"
	var/ignored = left + right
	right = null
	sleep(1)
	scratch_resleep_observation = istype(locate(weak), /datum/scratch_subject)
	return ignored

/proc/t10()
	return scratch_resleep_observation

/world/New()
	var/list/out = list("T1=[t1()]", "T2=[t2()]", "T3=[t3()]", "T4=[t4()]", "T5=[t5()]", "T6=[t6()]", "T7=[t7()]", "T8=[t8()]")
	scratch_sleep_start()
	out += "T9=[t9()]"
	scratch_sleep_again()
	out += "T10=[t10()]"
	text2file(jointext(out, "\n"), "oracle_scratchroots.txt")
