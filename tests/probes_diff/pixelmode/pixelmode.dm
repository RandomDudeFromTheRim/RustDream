// world.movement_mode = PIXEL_MOVEMENT_MODE: DMB flags2 readback, Enter/Exit
// skipping turf contents, and pixel-mode collision/group swap.

/world
	maxx = 8
	maxy = 8
	maxz = 1
	movement_mode = PIXEL_MOVEMENT_MODE

/obj/pm2_wall
	density = 1

/mob/pm2_mob
	density = 1

/proc/t1()
	return "[world.movement_mode]|[world.movement_mode == PIXEL_MOVEMENT_MODE]"

// T2: In PIXEL_MOVEMENT_MODE, turf.Enter() checks only the turf, not its contents
/proc/t2()
	var/turf/T = locate(4, 4, 1)
	var/obj/pm2_wall/W = new(T)
	var/mob/pm2_mob/M = new(locate(3, 4, 1))
	var/enter_ok = T.Enter(M)
	var/move_ok = M.Move(T, EAST)
	var/res = "enter=[enter_ok]|move=[move_ok]|at=[M.x],[M.y]"
	del(M)
	del(W)
	return res

// T3: In PIXEL_MOVEMENT_MODE, dense mobs in the same group allow Cross()
/proc/t3()
	var/mob/pm2_mob/A = new(locate(2, 2, 1))
	var/mob/pm2_mob/B = new(locate(3, 2, 1))
	var/c0 = B.Cross(A)
	B.group += A
	var/c1 = B.Cross(A)
	var/m1 = A.Move(locate(3, 2, 1), EAST)
	var/res = "c0=[c0]|c1=[c1]|m1=[m1]|a=[A.x],[A.y]|b=[B.x],[B.y]"
	del(A)
	del(B)
	return res
