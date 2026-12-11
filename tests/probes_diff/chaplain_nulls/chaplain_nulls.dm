/proc/number_or_default(value)
	if(isnull(value))
		return -1
	return 8 - value

/proc/value_is_null(value)
	return isnull(value) + 1

/proc/t1()
	for(var/i = 1, i < 32, i++)
		number_or_default(3)
	return "[number_or_default(null)]:[number_or_default(3)]"

/proc/t2()
	for(var/i = 1, i < 32, i++)
		value_is_null(i)
	var/datum/receiver = new
	var/datum/alias = receiver
	var/live = value_is_null(receiver)
	del(receiver)
	return "[live]:[value_is_null(alias)]:[value_is_null()]:[value_is_null("text")]:[value_is_null(list())]"

/proc/t3()
	for(var/i = 1, i < 32, i++)
		number_or_default(3)
	try
		return number_or_default("text")
	catch(var/exception/e)
		return e.name

/proc/accumulate_or_default(value)
	if(isnull(value))
		return -1
	var/i = 0
	var/sum = value
	while(i < 128)
		sum += 0.25
		i++
	return sum

/proc/bench_null_args()
	var/result = 0
	for(var/i = 1, i <= 3000, i++)
		result += accumulate_or_default(null)
		result += accumulate_or_default(1)
	return result
