/world
	name = "Transform Isolation Probe"
	tick_lag = 1

/proc/dump(var/matrix/M)
	if (isnull(M))
		return "null"
	return "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"

/proc/t1()
	var/mob/A = new
	var/mob/B = new
	A.transform.Scale(2)
	return "a=[dump(A.transform)]|b=[dump(B.transform)]|same=[A.transform == B.transform]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_transformisolate.txt")
	world.log << "TRANSFORMISOLATE_DONE"
