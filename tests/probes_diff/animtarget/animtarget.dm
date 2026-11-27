// DD's remembered animate() target is global and cleared by the tick cleanup,
// not saved across sleep(). A sleeper that resumes before the cleanup can still
// continue the sequence; after the next cleanup it cannot.

/world
	name = "animate target lifetime probe"
	tick_lag = 1
	maxx = 1
	maxy = 1
	maxz = 1

/obj/thing
	icon_state = "a"

var/global/animtarget_t1 = ""
var/global/animtarget_t2 = ""

/proc/animtarget_err(x)
	if (istype(x, /exception))
		var/exception/e = x
		return "ERR:[copytext(e.name, 1, 22)]"
	return "ok:[x]"

/proc/animtarget_continue(label)
	try
		animate(alpha = 10, time = 5)
		return "[label]=ok"
	catch (var/e)
		return "[label]=[animtarget_err(e)]"

/proc/t1()
	return "after1=[animtarget_t1];"

/proc/t2()
	return "after2=[animtarget_t2];"

// --exec-seq advances one tick between steps, so rustyond can observe the two
// sleeper resumes the way dd.exe's /world/New does naturally.
/proc/animtarget_go()
	var/obj/thing/O = new(locate(1,1,1))
	animate(O, alpha = 1, time = 5)
	sleep(1)
	animtarget_t1 = animtarget_continue("a")
	sleep(1)
	animtarget_t2 = animtarget_continue("b")
	return ""

/proc/animtarget_tick()
	return ""

/world/New()
	..()
	animtarget_go()
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_animtarget.txt")
	world.log << "ANIMTARGET_DONE"
