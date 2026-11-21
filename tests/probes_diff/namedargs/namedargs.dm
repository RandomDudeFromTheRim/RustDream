/proc/f(a = 1, b = 2, c = 3)
	return "[a]|[b]|[c]"

/proc/t1()
	return f(b = 20)

/proc/t2()
	var/list/L = list("b" = 30)
	return f(a = 10, c = L["b"])

/proc/t3()
	return f(c = 7, a = 3, b = 9)

/world/New()
	text2file("T1=[t1()]\n", "oracle_namedargs.txt")
	text2file("T2=[t2()]\n", "oracle_namedargs.txt")
	text2file("T3=[t3()]\n", "oracle_namedargs.txt")
	world.log << "NAMEDARGS_DONE"
