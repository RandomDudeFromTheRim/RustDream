/proc/rounds_each_operation(x)
	var/y = x + 1
	return y - x

/proc/select_number(x)
	if(x == 0)
		return 7
	return 3

/proc/count_steps(n, x)
	var/i = 0
	var/s = x
	while(i < n)
		s += 0.75
		i++
	return s

/proc/divide_number(x, y)
	return x / y

/proc/check_overflow(x)
	var/y = x * 2
	return y > x

/proc/t1()
	return rounds_each_operation(16777216)

/proc/t2()
	return select_number("text")

/proc/t3()
	return count_steps(10, -5)

/proc/t4()
	return count_steps(5000, 3.5)

/proc/t5()
	try
		return divide_number(8, 0)
	catch(var/exception/e)
		return e.name

/proc/t6()
	return divide_number(8, 2)

/proc/t7()
	return select_number(0) + select_number(-1)

/proc/t8()
	return check_overflow(2e38)
