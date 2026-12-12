/proc/dot_total(n)
	. = n + 1
	. = . * 2

/datum/chaplain_dot

/datum/chaplain_dot/proc/value(n)
	return n * 2

/datum/chaplain_dot/child/value(n)
	. = ..()
	. = . + n

/proc/dot_delegate(as_text)
	if(as_text)
		return "text"
	return 1

/proc/dot_before_call(n, as_text)
	. = n + 4
	return (dot_delegate(as_text) == 1) + .

/proc/dot_assignment_expression(n)
	var/assigned = (. = n + 1)
	return assigned + .

/proc/dot_unset(n)
	return . + n

/proc/t1()
	for(var/i = 1, i < 32, i++)
		dot_total(i)
	return dot_total(5)

/proc/t2()
	var/datum/chaplain_dot/child/receiver = new
	for(var/i = 1, i < 32, i++)
		receiver.value(i)
	return receiver.value(5)

/proc/t3()
	for(var/i = 1, i < 32, i++)
		dot_before_call(i, 0)
	return "[dot_before_call(5, 0)]:[dot_before_call(5, 1)]"

/proc/t4()
	for(var/i = 1, i < 32, i++)
		dot_assignment_expression(i)
	return dot_assignment_expression(7)

/proc/t5()
	for(var/i = 1, i < 32, i++)
		dot_unset(i)
	return dot_unset(5)
