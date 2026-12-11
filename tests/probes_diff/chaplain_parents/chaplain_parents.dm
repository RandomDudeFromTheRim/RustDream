var/global/parent_calls = 0
var/global/parent_yield = ""

/datum/chaplain_parent

/datum/chaplain_parent/proc/forwarded(value, mode)
	parent_calls++
	if(mode == 1)
		return "text"
	if(mode == 2)
		sleep(1)
	if(mode == 3)
		CRASH("parent failed")
	return value * 2

/datum/chaplain_parent/proc/explicit(value)
	parent_calls++
	return value - 2

/datum/chaplain_parent/child/forwarded(value, mode)
	value = value + 1
	return value + (..() == 8)

/datum/chaplain_parent/child/explicit(value)
	if(..(value + 1))
		return value + 9
	return value + 2

/proc/warm_parent(datum/chaplain_parent/child/receiver)
	for(var/i = 1, i < 32, i++)
		receiver.forwarded(3, 0)
	parent_calls = 0

/proc/t1()
	var/datum/chaplain_parent/child/receiver = new
	warm_parent(receiver)
	var/result = receiver.forwarded(3, 0)
	return "[result]:[parent_calls]"

/proc/t2()
	var/datum/chaplain_parent/child/receiver = new
	warm_parent(receiver)
	var/result = receiver.forwarded(3, 1)
	return "[result]:[parent_calls]"

/proc/t3()
	var/datum/chaplain_parent/child/receiver = new
	for(var/i = 1, i < 32, i++)
		receiver.explicit(1)
	parent_calls = 0
	return "[receiver.explicit(1)]:[receiver.explicit(2)]:[parent_calls]"

/proc/t4()
	var/datum/chaplain_parent/child/receiver = new
	warm_parent(receiver)
	try
		receiver.forwarded(3, 3)
	catch(var/exception/e)
		return "[e.name]:[parent_calls]"
	return "missing error"

/proc/yield_begin()
	var/datum/chaplain_parent/child/receiver = new
	warm_parent(receiver)
	parent_yield = "waiting"
	var/result = receiver.forwarded(3, 2)
	parent_yield = "done:[result]:[parent_calls]"

/proc/yield_status()
	return parent_yield
