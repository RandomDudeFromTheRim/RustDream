// step/walk built-ins, with and without the trailing speed argument: return values,
// where the mover ends up, and that the operand stack stays balanced.
/world
	maxx = 10
	maxy = 10
	maxz = 1

/mob/sp
/obj/sp_target

/proc/mk(x, y)
	var/mob/sp/M = new(locate(x, y, 1))
	return M

/proc/pos(atom/A)
	return "[A.x],[A.y]"

/proc/t1()
	var/mob/M = mk(5, 5)
	var/a = step(M, NORTH)
	var/b = step(M, NORTH, 4)
	var/p = pos(M)
	del M
	return "[a]|[b]|[p]|after"

/proc/t2()
	var/mob/M = mk(5, 5)
	var/obj/T = new /obj/sp_target(locate(8, 5, 1))
	var/a = step_to(M, T)
	var/b = step_to(M, T, 0, 4)
	var/c = step_to(M, T, 5)
	return "[a]|[b]|[c]|[pos(M)]"

/proc/t3()
	var/mob/M = mk(5, 5)
	var/obj/T = new /obj/sp_target(locate(5, 7, 1))
	var/a = step_towards(M, T)
	var/b = step_towards(M, T, 4)
	var/c = step_towards(M, T)
	return "[a]|[b]|[c]|[pos(M)]"

/proc/t4()
	var/mob/M = mk(5, 5)
	var/obj/T = new /obj/sp_target(locate(6, 5, 1))
	var/a = step_away(M, T)
	var/b = step_away(M, T, 5, 4)
	var/c = step_away(M, T, 2)
	return "[a]|[b]|[c]|[pos(M)]"

/proc/t5()
	var/mob/M = mk(5, 5)
	var/a = step_rand(M)
	var/b = step_rand(M, 4)
	return "[a]|[b]|[get_dist(M, locate(5, 5, 1)) <= 2]"

/proc/t6()
	var/mob/M = mk(5, 5)
	var/obj/T = new /obj/sp_target(locate(8, 8, 1))
	walk(M, NORTH)
	walk(M, NORTH, 1, 4)
	walk_to(M, T, 0, 1, 4)
	walk_towards(M, T, 1, 4)
	walk_away(M, T, 5, 1, 4)
	walk_rand(M, 1, 4)
	walk(M, 0)
	var/list/L = list(1, 2, 3)
	return "[pos(M)]|[L.len]|[L[3]]"

/proc/t7()
	var/mob/M = mk(1, 10)
	var/a = step(M, NORTH)
	var/b = step(M, WEST, 2)
	return "[a]|[b]|[pos(M)]"

/proc/t8()
	var/mob/M = mk(5, 5)
	var/obj/T = new /obj/sp_target(locate(5, 5, 1))
	var/a = step_to(M, T)
	var/b = step_towards(M, T)
	return "[a]|[b]|[pos(M)]"

/world/New()
	var/out = ""
	for (var/i in 1 to 8)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_stepspeed.txt")
