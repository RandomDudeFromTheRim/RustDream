// A caller held only by its own frame local must keep that list alive while an
// inner proc sleeps twice. Re-sleeping moves the outer continuation; a shallow
// clone would release the owner count while the local still points at the list.

/world
	name = "resleep roots probe"
	tick_lag = 1
	maxx = 1
	maxy = 1
	maxz = 1

var/global/resleep_result = "before"
var/global/stack_result = "before"

/proc/stack_sleeper()
	sleep(1)
	var/datum/force = new
	refcount(force)
	sleep(1)
	return 1

/proc/consume_stack(list/L, unused)
	stack_result = "[L[1]]:[L.len]"

/proc/stack_start()
	stack_result = "before"
	consume_stack(list("stack"), stack_sleeper())
	return ""

/proc/resleep_sleeper()
	sleep(1)
	sleep(1)
	return 1

/proc/resleep_start()
	var/list/L = list("live")
	resleep_result = "before"
	resleep_sleeper()
	resleep_result = "[L[1]]:[L.len]"
	return ""

/proc/resleep_tick()
	return ""

/proc/t1()
	return resleep_result

/proc/t2()
	return stack_result

/world/New()
	..()
	resleep_start()
	text2file("T1=[t1()]\n", "oracle_resleeproots.txt")
	stack_start()
	text2file("T2=[t2()]\n", "oracle_resleeproots.txt")
