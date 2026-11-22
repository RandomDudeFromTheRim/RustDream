/world
	name = "istype instance probe"
	tick_lag = 1

/datum/insttest
	var/a = 1

/mob/insttest
	var/a = 1

/proc/t1()
	var/image/I = new
	var/mob/insttest/M = new
	var/datum/insttest/D = new
	return "ii=[istype(I,I)]|im=[istype(I,M)]|mi=[istype(M,I)]|dd=[istype(D,D)]|dm=[istype(D,M)]|md=[istype(M,D)]|ipath=[istype(I,/image)]|mpath=[istype(M,/mob)]|dpath=[istype(D,/datum)]"

/proc/t2()
	var/image/I = new
	var/mob/insttest/M = new
	var/appear = M.appearance
	return "ia=[istype(I,appear)]|ma=[istype(M,appear)]|ai=[istype(appear,I)]|am=[istype(appear,M)]|aa=[istype(appear,appear)]|tag=[istype(M, null)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_istypeinst.txt")
	world.log << "ISTYPEINST_DONE"
