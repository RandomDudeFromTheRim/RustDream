// Source-review gates for step_towards that were previously unverified by probe:
// non-map/loose targets, z mismatch, negative Speed, and atom resolution.
/world
	maxx = 10
	maxy = 10
	maxz = 2

/datum/stepsrc_stub
/mob/stepsrc
/obj/stepsrc_target

/proc/pos(atom/A)
	if(isnull(A))
		return "-"
	return "[A.x],[A.y],[A.z]"

/proc/mk(x = 5, y = 5, z = 1)
	var/mob/stepsrc/M = new(locate(x, y, z))
	M.density = FALSE
	return M

/proc/mkobj(x = 5, y = 5, z = 1)
	var/obj/stepsrc_target/T = new(locate(x, y, z))
	T.density = FALSE
	return T

// A non-map datum has no loc to resolve, so there is no direction.
/proc/t1()
	var/mob/stepsrc/M = mk()
	var/datum/stepsrc_stub/D = new
	var/a = step_towards(M, D)
	. = "[a]|[pos(M)]"
	del M
	del D
	return .

// An atom with a null loc cannot resolve to a turf either.
/proc/t2()
	var/mob/stepsrc/M = mk()
	var/obj/stepsrc_target/T = new
	var/a = step_towards(M, T)
	. = "[a]|[pos(M)]|[isnull(T.loc)]"
	del M
	del T
	return .

// A turf target on another z with the same x/y behaves like a same-tile target.
/proc/t3()
	var/mob/stepsrc/M = mk()
	var/turf/T = locate(5, 5, 2)
	var/a = step_towards(M, T)
	. = "[a]|[pos(M)]"
	del M
	return .

// get_step_towards applies the direction even when it is zero: M's own turf.
/proc/t4()
	var/mob/stepsrc/M = mk()
	var/turf/T = locate(5, 5, 2)
	var/turf/S = get_step_towards(M, T)
	. = "[pos(S)]|[pos(M)]"
	del M
	return .

// Same z mismatch through an atom target.
/proc/t5()
	var/mob/stepsrc/M = mk()
	var/obj/stepsrc_target/T = mkobj(5, 5, 2)
	var/a = step_towards(M, T)
	. = "[a]|[pos(M)]|[pos(T)]"
	del M
	del T
	return .

// 0x121 takes the absolute value of Speed; a tile mover still steps once.
/proc/t6()
	var/mob/stepsrc/M = mk()
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(M, T, -4)
	. = "[a]|[pos(M)]"
	del M
	return .

// A distant atom target on the same z still resolves to its turf.
/proc/t7()
	var/mob/stepsrc/M = mk()
	var/obj/stepsrc_target/T = mkobj(5, 7, 1)
	var/a = step_towards(M, T)
	. = "[a]|[pos(M)]|[pos(T)]"
	del M
	del T
	return .

// A non-map source cannot resolve to a turf either.
/proc/t8()
	var/datum/stepsrc_stub/D = new
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(D, T)
	. = "[a]"
	del D
	return .

// A plain number target has no loc.
/proc/t9()
	var/mob/stepsrc/M = mk()
	var/a = step_towards(M, 42)
	. = "[a]|[pos(M)]"
	del M
	return .
