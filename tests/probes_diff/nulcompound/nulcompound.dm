/world
	name = "Null Compound Probe"
	tick_lag = 1

/proc/show(v)
	if(islist(v))
		var/list/L = v
		return "list([L.len])"
	return "[v]"

/proc/t1()
	var/a
	a |= 1
	return "plain_num=[show(a)]"

/proc/t2()
	var/a
	try
		a |= list(1, 2)
		return "plain_list=[show(a)]"
	catch(var/exception/e)
		return "plain_list=err:[e.name]"

/proc/t3()
	var/list/a
	a |= 1
	return "typed_list_num=[show(a)]"

/proc/t4()
	var/list/a
	a |= list(1, 2)
	return "typed_list_list=[show(a)]"

/proc/t5()
	var/a
	a &= 3
	return "plain_and=[show(a)]"

/proc/t6()
	var/a
	try
		a &= list(1, 2)
		return "plain_and_list=[show(a)]"
	catch(var/exception/e)
		return "plain_and_list=err:[e.name]"

/proc/t7()
	var/a
	try
		a |= "t"
		return "plain_text=[show(a)]"
	catch(var/exception/e)
		return "plain_text=err:[e.name]"

/proc/t8()
	var/a
	try
		a |= new /datum
		return "plain_datum=[show(a)]"
	catch(var/exception/e)
		return "plain_datum=err:[e.name]"

/proc/t9()
	var/a
	try
		a |= /datum
		return "plain_type=[show(a)]"
	catch(var/exception/e)
		return "plain_type=err:[e.name]"

/proc/t10()
	var/a
	a |= null
	return "null_null=[show(a)]"

/proc/t11()
	var/a = 5
	a |= null
	return "num_null=[show(a)]"

/proc/t12()
	var/a = 5
	try
		a |= list(1, 2)
		return "num_list=[show(a)]"
	catch(var/exception/e)
		return "num_list=err:[e.name]"

/proc/t13()
	var/list/a = list(1)
	a |= 2
	return "list_num=[show(a)]"

/proc/t14()
	var/list/a = list(1)
	a |= list(2, 3)
	return "list_list=[show(a)]"

/proc/t15()
	var/a = 5
	a &= list(1, 2)
	return "num_and_list=[show(a)]"

/proc/t16()
	var/a = 5
	a &= "t"
	return "num_and_text=[show(a)]"

/proc/t17()
	var/a
	a &= "t"
	return "null_and_text=[show(a)]"

/world/New()
	var/text = ""
	text += "T1=[t1()]\n"
	text += "T2=[t2()]\n"
	text += "T3=[t3()]\n"
	text += "T4=[t4()]\n"
	text += "T5=[t5()]\n"
	text += "T6=[t6()]\n"
	text += "T7=[t7()]\n"
	text += "T8=[t8()]\n"
	text += "T9=[t9()]\n"
	text += "T10=[t10()]\n"
	text += "T11=[t11()]\n"
	text += "T12=[t12()]\n"
	text += "T13=[t13()]\n"
	text += "T14=[t14()]\n"
	text += "T15=[t15()]\n"
	text += "T16=[t16()]\n"
	text += "T17=[t17()]\n"
	text2file(text, "oracle_nulcompound.txt")
	world.log << "NULCOMPOUND DONE"
	del src
