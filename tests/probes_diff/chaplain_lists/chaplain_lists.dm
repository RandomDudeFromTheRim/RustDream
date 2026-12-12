/proc/list_number(list/values, n)
	return values[n]

/proc/t1()
	var/list/values = list(2, 4, 6)
	for(var/i = 1, i <= 32, i++)
		list_number(values, 1)
	return "[list_number(values, 1.5)]:[list_number(values, 3)]"

/proc/t2()
	var/list/values = list(2, 4, 6)
	for(var/i = 1, i <= 32, i++)
		list_number(values, 1)
	values[1] = "text"
	return list_number(values, 1)

/proc/t3()
	var/list/values = list(2, 4, 6)
	for(var/i = 1, i <= 32, i++)
		list_number(values, 1)
	try
		return list_number(values, 4)
	catch(var/exception/e)
		return e.name
