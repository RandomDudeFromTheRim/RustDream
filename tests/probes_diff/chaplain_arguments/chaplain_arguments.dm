var/global/disposed_arguments = 0

/datum/chaplain_argument

/datum/chaplain_argument/Del()
	disposed_arguments++
	return ..()

/proc/add_default(n = 7)
	return n + 2

/proc/argument_delegate(as_text)
	if(as_text)
		return "text"
	return 4

/proc/store_then_delegate(n, as_text)
	n = 10 + n
	return (argument_delegate(as_text) == 4) + n

/proc/replace_argument(n)
	n = 5
	return n + 2

/proc/keep_assignment(n)
	var/assigned = (n = 7)
	return assigned + isnull(n) + n

/proc/t1()
	for(var/i = 1, i < 32, i++)
		add_default(4)
	return "[add_default()]:[add_default(null)]:[add_default(4)]"

/proc/t2()
	for(var/i = 1, i < 32, i++)
		store_then_delegate(1, 0)
	return "[store_then_delegate(1, 0)]:[store_then_delegate(1, 1)]"

/proc/t3()
	disposed_arguments = 0
	for(var/i = 1, i < 32, i++)
		replace_argument(i)
	var/result = replace_argument(new /datum/chaplain_argument)
	return "[result]:[disposed_arguments]"

/proc/t4()
	for(var/i = 1, i < 32, i++)
		keep_assignment(1)
	return "[keep_assignment(null)]:[keep_assignment(5)]"
