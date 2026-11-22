#define isimage(thing) (istype(thing, /image))
#define isdatum(thing) (istype(thing, /datum))
#define ispath2(thing) (ispath(thing))
#define isappearance(thing) (!isimage(thing) && !ispath2(thing) && istype(magic_appearance_detecting_image, thing))
#define TYPEID(thing) copytext(ref(thing), 4, 6)

var/image/magic_appearance_detecting_image = new /image

/world
	name = "isappearance probe"
	tick_lag = 1

/proc/t1()
	var/mob/M = new
	var/a = M.appearance
	return "[TYPEID(a)]|[isappearance(a)]|[isimage(a)]|[isdatum(a)]|[ispath2(a)]|[istype(magic_appearance_detecting_image, a)]"

/proc/t2()
	var/image/I = new
	return "[isappearance(I)]|[isimage(I)]|[istype(magic_appearance_detecting_image, I)]"

/proc/t3()
	var/datum/D = new
	return "[isappearance(D)]|[isdatum(D)]|[istype(magic_appearance_detecting_image, D)]"

/proc/t4()
	return "[isappearance(/image)]|[isappearance(null)]|[isappearance(1)]|[isappearance("x")]"

/proc/t5()
	var/list/L = list(1)
	return "[isappearance(L)]|[istype(magic_appearance_detecting_image, L)]"

/proc/t6()
	var/mob/M = new
	var/a = M.appearance
	var/datum/vars_target = locate(ref(a))
	return "[isnull(vars_target)]|[istype(vars_target, /datum)]|[ref(vars_target) == ref(a)]|[TYPEID(vars_target)]|[isappearance(vars_target)]"

/proc/t7()
	var/mob/M = new
	var/a = M.appearance
	var/mutable_appearance/MA = new(a)
	return "[MA.type]|[TYPEID(MA)]|[isappearance(MA)]|[istype(MA, /mutable_appearance)]"

/proc/t8()
	var/mob/M = new
	var/a = M.appearance
	var/image/I = new
	return "[istype(a, a)]|[istype(I, a)]|[istype(new /mutable_appearance, a)]|[istype(new /datum, a)]"

/proc/t9()
	var/mob/M = new
	var/a = M.appearance
	return "[istype(list(1), a)]|[istype(1, a)]|[istype("x", a)]|[istype(/image, a)]|[istype(null, a)]"

/proc/t10()
	var/image/I = new
	return "[istype(I, 1)]|[istype(I, "x")]|[istype(I, list(1))]|[istype(I, null)]|[istype(I, /datum)]|[istype(I, /image)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\n", "oracle_isappearance.txt")
	world.log << "ISAPPEARANCE_DONE"
