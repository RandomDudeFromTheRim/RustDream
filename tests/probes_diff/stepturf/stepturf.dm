/world
	maxx = 10
	maxy = 10
	maxz = 1

/mob/st
/obj/st_mover
	var/anchored = FALSE
/obj/st_target

/proc/pos(atom/A)
	return "[A.x],[A.y]"

// Movers and target objs are non-dense: each check runs in the same world, so
// a dense atom left on a turf would block the following checks.
/proc/mk(x, y)
	var/mob/st/M = new(locate(x, y, 1))
	M.density = FALSE
	return M

/proc/mkobj(x, y)
	var/obj/T = new /obj/st_target(locate(x, y, 1))
	T.density = FALSE
	return T

/proc/mkdense(x, y)
	var/mob/st/M = new(locate(x, y, 1))
	M.density = TRUE
	return M

/proc/mkobjdense(x, y)
	var/obj/T = new /obj/st_target(locate(x, y, 1))
	T.density = TRUE
	return T

// Target is an adjacent turf: the TG projectile call shape.
/proc/t1()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// Target is a turf two tiles away.
/proc/t2()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 7, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// Target is an obj standing on the adjacent turf.
/proc/t3()
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobj(5, 6)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// Target is an obj standing two tiles away.
/proc/t4()
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobj(5, 7)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// Same target turf as the mover.
/proc/t5()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 5, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// Adjacent turf with a speed argument.
/proc/t6()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(M, T, 4)
	return "[a]|[pos(M)]"

// Diagonal adjacent turf.
/proc/t7()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(6, 6, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// get_step_towards returns the same destination step_towards should use.
/proc/t8()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 6, 1)
	var/turf/S = get_step_towards(M, T)
	return "[pos(S)]|[pos(M)]"

/proc/step_turf_speed(speed)
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(M, T, speed)
	return "[a]|[pos(M)]"

/proc/t9()
	return step_turf_speed(0)
/proc/t10()
	return step_turf_speed(1)
/proc/t11()
	return step_turf_speed(16)
/proc/t12()
	return step_turf_speed(31)
/proc/t13()
	return step_turf_speed(32)
/proc/t14()
	return step_turf_speed(64)

// A distant turf with an explicit pixel speed.
/proc/t15()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(5, 7, 1)
	var/a = step_towards(M, T, 32)
	return "[a]|[pos(M)]"

// A distant obj with an explicit pixel speed.
/proc/t16()
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobj(5, 7)
	var/a = step_towards(M, T, 4)
	return "[a]|[pos(M)]"

// Anchored mover, as TG projectiles are.
/proc/t17()
	var/obj/st_mover/M = new(locate(5, 5, 1))
	M.density = FALSE
	M.anchored = TRUE
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

// Distant diagonal turf.
/proc/t18()
	var/mob/st/M = mk(5, 5)
	var/turf/T = locate(6, 7, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]"

/proc/step_obj_speed(speed)
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobj(5, 7)
	var/a = step_towards(M, T, speed)
	return "[a]|[pos(M)]"

/proc/t19()
	return step_obj_speed(0)
/proc/t20()
	return step_obj_speed(1)
/proc/t21()
	return step_obj_speed(16)
/proc/t22()
	return step_obj_speed(32)
/proc/t23()
	return step_obj_speed(64)

/proc/t24()
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobj(5, 6)
	var/a = step_towards(M, T, 32)
	return "[a]|[pos(M)]"

// Two calls toward the same distant obj: the second starts adjacent to it.
/proc/t25()
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobj(5, 7)
	var/a = step_towards(M, T)
	var/b = step_towards(M, T)
	return "[a]|[b]|[pos(M)]"

// A second mover still on the old tile, to check that stale atoms do not gate.
/proc/t26()
	var/mob/st/M = mk(5, 5)
	var/mob/st/Blocker = mk(5, 6)
	var/turf/T = locate(5, 6, 1)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]|[pos(Blocker)]"

// Dense mover and dense target atom: the target's own turf is blocked. Delete
// the dense target so it cannot confound the later non-dense-target check.
/proc/t27()
	var/mob/st/M = mkdense(5, 5)
	var/obj/T = mkobjdense(5, 6)
	var/a = step_towards(M, T)
	var/td = T.density
	del T
	return "[a]|[pos(M)]|[M.density]|[td]"

/proc/t28()
	var/mob/st/M = mkdense(5, 5)
	var/obj/T = mkobjdense(5, 6)
	var/a = step_towards(M, T, 4)
	var/td = T.density
	del T
	return "[a]|[pos(M)]|[M.density]|[td]"

/proc/t29()
	var/mob/st/M = mk(5, 5)
	var/obj/T = mkobjdense(5, 6)
	var/a = step_towards(M, T)
	var/td = T.density
	del T
	return "[a]|[pos(M)]|[M.density]|[td]"

// Dense mover and non-dense target atom: with no stale dense atom left on the
// destination turf, normal Cross checks let the mover enter.
/proc/t30()
	var/mob/st/M = mkdense(5, 5)
	var/obj/T = mkobj(5, 6)
	var/a = step_towards(M, T)
	return "[a]|[pos(M)]|[M.density]|[T.density]"
