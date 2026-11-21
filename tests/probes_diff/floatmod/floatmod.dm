// %% (float modulo) and %%= (AugFloatMod, a Variable operand), against dd.exe.
/datum/fm_holder
	var/v = 7.25

/proc/t1()
	var/x = 5.5
	x %%= 2
	return "[x]"

/proc/t2()
	var/a = -5.5
	var/b = 2
	return "[a %% b]|[5.5 %% -b]|[a %% -b]|[7 %% 2.5]"

/proc/t3()
	var/x = -5.5
	x %%= 2
	var/y = 5.5
	y %%= -2
	return "[x]|[y]"

/proc/t4()
	var/y = 5.5
	y %= 2
	var/z = -7
	z %= 3
	return "[5.5 % 2]|[-7 % 3]|[y]|[z]"

/proc/t5()
	var/list/L = list(9.5, 3)
	L[1] %%= 2
	var/datum/fm_holder/h = new
	h.v %%= 3
	return "[L[1]]|[h.v]|after"

/proc/t6()
	var/x
	x %%= 4
	var/n = null
	return "[x]|[n %% 3]|[10 %% 3]"

/proc/t7()
	var/x = 5.5
	x %%= 2
	var/y = x + 100
	return "chain=[x]|[y]"

/proc/t8()
	var/a = 5.5
	var/b = 2
	var/c = -7.5
	var/big = 16777216
	return "[a % b]|[c % b]|[a % 2.5]|[big % 7]|[a %% 0.75]"

/proc/t9()
	var/x = 10
	try
		x %%= 0
	catch(var/exception/e)
		return "err=[e.name]"
	return "x=[x]"

/proc/t10()
	var/x = 10
	try
		x %= 0
	catch(var/exception/e)
		return "err=[e.name]"
	return "x=[x]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\n","oracle_floatmod.txt")
