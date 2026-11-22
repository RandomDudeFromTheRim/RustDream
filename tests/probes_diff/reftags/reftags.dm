#define TYPEID_NULL "TYPEID_NULL"
#define TYPEID_NORMAL_LIST "f"
#define GET_TYPEID(R) (((length(R) <= 10) ? TYPEID_NULL : copytext(R, 4, -7)))
#define IS_NORMAL_LIST(L) (GET_TYPEID("\ref[L]") == TYPEID_NORMAL_LIST)
#define TYPEID(thing) copytext(ref(thing), 4, 6)

/world
	name = "ref tag probe"
	tick_lag = 1

/proc/t1()
	var/datum/D = new
	return GET_TYPEID(ref(D))

/proc/t2()
	var/mob/M = new
	return GET_TYPEID(ref(M))

/proc/t3()
	var/obj/O = new
	return GET_TYPEID(ref(O))

/proc/t4()
	var/image/I = new
	return GET_TYPEID(ref(I))

/proc/t5()
	var/mutable_appearance/MA = new
	return GET_TYPEID(ref(MA))

/proc/t6()
	var/list/L = list()
	return GET_TYPEID(ref(L))

/proc/t7()
	var/list/A = alist()
	return GET_TYPEID(ref(A))

/proc/t8()
	var/mob/M = new
	return GET_TYPEID(ref(M.appearance))

/proc/t9()
	return GET_TYPEID(ref("x"))

/proc/t10()
	return GET_TYPEID(ref(1))

/proc/t11()
	return GET_TYPEID(ref(null))

/proc/t12()
	var/turf/T = locate(1, 1, 1)
	return GET_TYPEID(ref(T))

/proc/t13()
	var/area/A = new
	return GET_TYPEID(ref(A))

/proc/t14()
	var/list/L = list("a" = 1)
	var/list/A = alist("a" = 1)
	return "[GET_TYPEID(ref(L))]|[GET_TYPEID("\ref[L]")]|[IS_NORMAL_LIST(L)]|[IS_NORMAL_LIST(A)]"

/proc/t15()
	var/list/L = list("a" = 1)
	var/x = locate(ref(L))
	return "[islist(x)]|[length(x)]|[x["a"]]"

/proc/t16()
	var/F = filter(type="angular_blur")
	var/r = ref(F)
	var/s = "\ref[F]"
	var/h = hascall(F, "Cut")
	return "[TYPEID(F)]|[GET_TYPEID(r)]|[GET_TYPEID(s)]|[h]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\nT11=[t11()]\nT12=[t12()]\nT13=[t13()]\nT14=[t14()]\nT15=[t15()]\nT16=[t16()]\n", "oracle_reftags.txt")
	world.log << "REFTAGS_DONE"
