/world
	name = "Matrix Debug Probe"
	tick_lag = 1

/proc/t1()
	var/matrix/M = matrix(1,2,3,4,5,6)
	var/before = "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"
	var/R = M.Scale(2,3)
	var/after = "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"
	return "before=[before]|after=[after]|same=[R == M]|type=[istype(M,/matrix)]"

/proc/t2()
	var/matrix/M = matrix()
	var/before = "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"
	var/R = M.Scale(2,3)
	var/after = "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"
	return "before=[before]|after=[after]|same=[R == M]|type=[istype(M,/matrix)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_matrixdebug.txt")
	world.log << "MATRIXDEBUG_DONE"
