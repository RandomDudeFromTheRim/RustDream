/datum/base/proc/ping(v = 2)
	return v + 1

/datum/base/child/ping(v = 2)
	return ..() + 10

/datum/base/verb/V()
	return 17

/datum/base/branch/deep

/datum/unrelated/proc/ping(v = 2)
	return 100 + v

/proc/t1()
	var/datum/base/D = new /datum/base/child
	return call(D, "ping")(3)

/proc/t2()
	var/datum/base/D = new /datum/base/branch/deep
	return "ping=[hascall(D, "ping")];absent=[hascall(D, "absent")];v=[hascall(D, "V")]"

/proc/t3()
	var/datum/base/D = new /datum/base/child
	return call(D, "V")()

/proc/t4()
	var/datum/base/D = new /datum/base/branch/deep
	var/datum/unrelated/U = new
	return "first=[call(D, "ping")(4)];other=[call(U, "ping")(4)];again=[call(D, "ping")()]"

/proc/bench()
	var/datum/base/D = new /datum/base/branch/deep
	var/sum = 0
	for(var/i in 1 to 250000)
		sum += call(D, "ping")(3)
	return sum == 1000000 ? 100 : 0
