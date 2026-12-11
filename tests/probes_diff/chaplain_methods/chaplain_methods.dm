var/global/method_hits = 0
var/global/method_yield = ""

/datum/chaplain_method
	proc/record(list/values, amount, mode)
		method_hits++
		if(mode == 1)
			return "text"
		if(mode == 2)
			sleep(1)
		if(mode == 3)
			CRASH("method failed")
		if(mode == 4)
			return values
		values[1] += amount
		return values[1]

	proc/forwards(value, amount, mode)
		if(value == "marker")
			return -1
		return (record(value, amount + 1, mode) == 12) + amount

	proc/note()
		method_hits++
		return 10

/proc/as_statement(datum/chaplain_method/receiver, amount)
	receiver.note()
	return amount + 1

/proc/warm_method(datum/chaplain_method/receiver, list/values)
	for(var/i = 1, i < 32, i++)
		receiver.forwards(values, 0, 0)
	method_hits = 0
	values[1] = 9

/proc/t1()
	var/datum/chaplain_method/receiver = new
	var/list/values = list(0)
	warm_method(receiver, values)
	var/result = receiver.forwards(values, 2, 0)
	return "[result]:[values[1]]:[method_hits]"

/proc/t2()
	var/datum/chaplain_method/receiver = new
	var/list/values = list(0)
	warm_method(receiver, values)
	var/result = receiver.forwards(values, 2, 1)
	return "[result]:[values[1]]:[method_hits]"

/proc/t3()
	var/datum/chaplain_method/receiver = new
	for(var/i = 1, i < 32, i++)
		as_statement(receiver, 0)
	method_hits = 0
	var/result = as_statement(receiver, 2)
	return "[result]:[method_hits]"

/proc/t4()
	var/datum/chaplain_method/receiver = new
	var/list/values = list(0)
	warm_method(receiver, values)
	try
		receiver.forwards(values, 2, 3)
	catch(var/exception/e)
		return "[e.name]:[method_hits]"
	return "missing error"

/proc/t5()
	var/datum/chaplain_method/receiver = new
	var/list/values = list(0)
	warm_method(receiver, values)
	var/result = receiver.forwards(values, 2, 4)
	return "[result]:[values[1]]:[method_hits]"

/proc/yield_begin()
	var/datum/chaplain_method/receiver = new
	var/list/values = list(0)
	warm_method(receiver, values)
	method_yield = "waiting"
	var/result = receiver.forwards(values, 2, 2)
	method_yield = "done:[result]:[values[1]]:[method_hits]"

/proc/yield_status()
	return method_yield
