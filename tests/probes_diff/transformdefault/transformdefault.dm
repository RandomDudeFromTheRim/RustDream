/world
	name = "Transform Default Probe"
	tick_lag = 1

/proc/dump(var/matrix/M)
	if (isnull(M))
		return "null"
	return "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"

/proc/t1()
	var/mob/M = new
	return "mob=[dump(M.transform)]"

/proc/t2()
	var/obj/O = new
	return "obj=[dump(O.transform)]"

/proc/t3()
	var/mob/H = new
	H.name = "live"
	return "human=[dump(H.transform)]"

/proc/t4()
	var/mutable_appearance/MA = new
	return "ma=[dump(MA.transform)]"

/proc/t5()
	var/image/I = new
	return "image=[dump(I.transform)]"

/proc/t6()
	var/mutable_appearance/MA = new
	MA.transform = MA.transform.Scale(2)
	return "scaled=[dump(MA.transform)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\n", "oracle_transformdefault.txt")
	world.log << "TRANSFORMDEFAULT_DONE"
