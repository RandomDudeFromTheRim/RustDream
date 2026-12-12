var/global/source_calls = 0

/datum/source_actor
	var/amount = 8

/datum/source_actor/proc/return_source(check)
	if(check + 1 < 0)
		return null
	return src

/datum/source_actor/proc/forward_source(bonus, erase)
	return observe_source(src, bonus + 1, erase) + 1

/datum/source_actor/proc/forward_with_dot(bonus, erase)
	. = 73
	return observe_source(src, bonus + 1, erase) + 1

/datum/source_actor/proc/erase_self()
	. = 19
	del(src)
	return 40

/proc/observe_source(datum/source_actor/target, bonus, erase)
	var/result = target.amount + bonus
	if(erase)
		del(target)
	source_calls++
	return result

/proc/t1()
	var/datum/source_actor/actor = new
	for(var/i = 1, i < 32, i++)
		actor.return_source(0)
	return actor.return_source(0) == actor

/proc/t2()
	var/datum/source_actor/actor = new
	for(var/i = 1, i < 32, i++)
		actor.forward_source(0, 0)
	source_calls = 0
	var/result = actor.forward_source(2, 1)
	return "[result]:[isnull(actor)]:[source_calls]"

/proc/t3()
	var/datum/source_actor/actor = new
	for(var/i = 1, i < 32, i++)
		actor.forward_with_dot(0, 0)
	source_calls = 0
	var/result = actor.forward_with_dot(2, 1)
	return "[result]:[isnull(actor)]:[source_calls]"

/proc/t4()
	var/datum/source_actor/actor = new
	var/result = actor.erase_self()
	return "[result]:[isnull(actor)]"
