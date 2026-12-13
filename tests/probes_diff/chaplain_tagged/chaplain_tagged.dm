var/global/tagged_runs = 0
var/global/tagged_yield = ""

/datum/tagged_value
	var/number = 20

/proc/tagged_echo(value)
	if(value == "marker")
		return "matched"
	return value

/proc/update_tagged(list/values, amount, pause)
	tagged_runs++
	if(pause)
		sleep(1)
	values[1] += amount
	return values[1]

/proc/tagged_call(value, amount, pause)
	if(value == "marker")
		return -1
	return update_tagged(value, amount + 1, pause) + 1

/proc/observe_tagged(datum/tagged_value/value, amount)
	return value.number + amount

/proc/tagged_division(value, denominator)
	if(value == "marker")
		return -1
	return observe_tagged(value, 12 / denominator) + 1

/proc/tagged_equality(left, right)
	if(left == "marker")
		return -1
	return left == right

/proc/echo_reference(value)
	tagged_runs++
	return value

/proc/tagged_result(value)
	if(value == "marker")
		return -1
	return echo_reference(value)

/proc/tagged_truth(value)
	if(value == "marker")
		return -1
	return !value

/proc/tagged_conditional(value, choose)
	return isnull(choose ? value : null) + 7

/proc/t1()
	for(var/i = 1, i < 32, i++)
		tagged_echo(i)
	var/list/values = list(1)
	var/datum/tagged_value/object = new
	var/datum/tagged_value/alias = object
	var/identity = tagged_echo(object) == object
	del(object)
	return "[tagged_echo("marker")]:[tagged_echo("sample")]:[tagged_echo(values) == values]:[identity]:[isnull(tagged_echo(alias))]"

/proc/t2()
	var/list/values = list(0)
	for(var/i = 1, i < 32, i++)
		tagged_call(values, 0, 0)
	tagged_runs = 0
	values[1] = 7
	var/result = tagged_call(values, 2, 0)
	return "[result]:[values[1]]:[tagged_runs]"

/proc/t3()
	var/datum/tagged_value/object = new
	for(var/i = 1, i < 32, i++)
		tagged_division(object, 2)
	var/result = tagged_division(object, 2)
	try
		tagged_division(object, 0)
	catch(var/exception/e)
		return "[result]:[e.name]"
	return "missing error"

/proc/t4()
	for(var/i = 1, i < 32, i++)
		tagged_equality(i, i)
	var/list/values = list(1)
	return "[tagged_equality(values, values)]:[tagged_equality("other", "other")]:[tagged_equality(null, 0)]"

/proc/t5()
	for(var/i = 1, i < 32, i++)
		tagged_result(i)
	tagged_runs = 0
	var/list/values = list(1)
	return "[tagged_result(values) == values]:[tagged_runs]"

/proc/t6()
	for(var/i = 1, i < 32, i++)
		tagged_truth(i)
		tagged_conditional(i, 1)
	var/list/values = list()
	var/datum/tagged_value/object = new
	return "[tagged_truth("")]:[tagged_truth(values)]:[tagged_conditional(object, 1)]:[tagged_conditional(object, 0)]"

/proc/yield_begin()
	var/list/values = list(0)
	for(var/i = 1, i < 32, i++)
		tagged_call(values, 0, 0)
	tagged_runs = 0
	values[1] = 7
	tagged_yield = "waiting"
	var/result = tagged_call(values, 2, 1)
	tagged_yield = "done:[result]:[values[1]]:[tagged_runs]"

/proc/yield_status()
	return tagged_yield
