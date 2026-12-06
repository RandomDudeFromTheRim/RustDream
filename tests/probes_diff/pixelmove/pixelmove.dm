// Pixel movement, collision bounds, swept clipping, overhangs, vector moves,
// slide subdivision, map-edge clipping, TILE_MOVER, and hook ordering.

/world
	maxx = 10
	maxy = 10
	maxz = 1

/turf/pm_open
	density = 0

/turf/pm_wall
	density = 1

/obj/pm_mover
	density = 1

/obj/pm_box
	density = 1

/obj/pm_log_mover
	density = 1
	var/list/log = null

/obj/pm_log_mover/Bump(atom/A)
	if(log)
		log += "Bump:[A.type]@[A.x],[A.y]"
	..()

/obj/pm_log_obj
	density = 0
	var/list/log = null

/obj/pm_log_obj/Cross(atom/movable/O)
	if(log)
		log += "Cross"
	return ..()

/obj/pm_log_obj/Crossed(atom/movable/O)
	if(log)
		log += "Crossed"
	..()

/obj/pm_log_obj/Uncross(atom/movable/O)
	if(log)
		log += "Uncross"
	return ..()

/obj/pm_log_obj/Uncrossed(atom/movable/O)
	if(log)
		log += "Uncrossed"
	..()

/turf/pm_log_turf
	var/list/log = null

/turf/pm_log_turf/Enter(atom/movable/O, atom/oldloc)
	if(log)
		log += "Enter:[x],[y]"
	return ..()

/turf/pm_log_turf/Entered(atom/movable/O, atom/oldloc)
	if(log)
		log += "Entered:[x],[y]"
	..()

/turf/pm_log_turf/Exit(atom/movable/O, atom/newloc)
	if(log)
		log += "Exit:[x],[y]"
	return ..()

/turf/pm_log_turf/Exited(atom/movable/O, atom/newloc)
	if(log)
		log += "Exited:[x],[y]"
	..()

/proc/pm_pos(atom/movable/M)
	return "[M.x],[M.y]:[M.step_x],[M.step_y]:[M.dir]"

/proc/pm_clear(x, y)
	new /turf/pm_open(locate(x, y, 1))

// T1: step() with pixel mover (step_size=8, explicit speed=12, tile boundary crossing)
/proc/t1()
	var/obj/pm_mover/M = new(locate(2, 2, 1))
	M.step_size = 8
	var/r1 = step(M, EAST)
	var/p1 = pm_pos(M)
	var/r2 = step(M, EAST, 28)
	var/p2 = pm_pos(M)
	var/r3 = step(M, NORTHEAST, 10)
	var/p3 = pm_pos(M)
	del(M)
	return "[r1]:[p1]|[r2]:[p2]|[r3]:[p3]"

// T2: Move() normalization across positive/negative tile edges & slide vs zero return values
/proc/t2()
	var/obj/pm_mover/M = new(locate(5, 5, 1))
	M.step_size = 16
	var/r0 = M.Move(M.loc, 0, 0, 0)
	var/r1 = M.Move(M.loc, EAST, 40, 0)
	var/p1 = pm_pos(M)
	var/r2 = M.Move(M.loc, WEST, -10, 0)
	var/p2 = pm_pos(M)
	var/r3 = M.Move(M.loc, SOUTH, M.step_x, -6)
	var/p3 = pm_pos(M)
	del(M)
	return "[r0]|[r1]:[p1]|[r2]:[p2]|[r3]:[p3]"

// T3: Vector destination in Move() and step()
/proc/t3()
	var/obj/pm_mover/M = new(locate(4, 4, 1))
	var/r1 = M.Move(vector(10, 6))
	var/p1 = pm_pos(M)
	var/r2 = step(M, vector(26, -10))
	var/p2 = pm_pos(M)
	del(M)
	return "[r1]:[p1]|[r2]:[p2]"

// T4: Swept collision clipping against a dense wall turf + Bump
/proc/t4()
	new /turf/pm_wall(locate(4, 3, 1))
	var/obj/pm_log_mover/M = new(locate(3, 3, 1))
	M.log = list()
	M.bound_width = 16
	M.bound_height = 16
	M.step_size = 24
	var/r1 = M.Move(M.loc, EAST, 24, 0)
	var/p1 = pm_pos(M)
	var/r2 = M.Move(M.loc, EAST, M.step_x + 8, 0)
	var/p2 = pm_pos(M)
	var/b = jointext(M.log, ";")
	del(M)
	pm_clear(4, 3)
	return "[r1]:[p1]|[r2]:[p2]|[b]"

// T5: Diagonal swept collision clipping along slope against an east wall
/proc/t5()
	new /turf/pm_wall(locate(4, 5, 1))
	new /turf/pm_wall(locate(4, 6, 1))
	var/obj/pm_mover/M = new(locate(3, 5, 1))
	M.bound_width = 16
	M.bound_height = 16
	M.step_size = 24
	var/r1 = M.Move(M.loc, NORTHEAST, 20, 10)
	var/p1 = pm_pos(M)
	del(M)
	pm_clear(4, 5)
	pm_clear(4, 6)
	return "[r1]:[p1]"

// T6: Long slide subdivision prevents tunneling past an obstacle in the middle
/proc/t6()
	new /turf/pm_wall(locate(4, 7, 1))
	var/obj/pm_mover/M = new(locate(3, 7, 1))
	M.bound_width = 16
	M.bound_height = 16
	M.step_size = 64
	var/r1 = M.Move(M.loc, EAST, 64, 0)
	var/p1 = pm_pos(M)
	del(M)
	pm_clear(4, 7)
	return "[r1]:[p1]"

// T7: Map edge clipping on west (x=1) and east (x=10) boundaries
/proc/t7()
	var/obj/pm_mover/M = new(locate(1, 5, 1))
	M.bound_width = 16
	M.bound_height = 16
	M.step_x = 6
	M.step_size = 16
	var/r1 = M.Move(M.loc, WEST, -10, 0)
	var/p1 = pm_pos(M)
	M.loc = locate(10, 5, 1)
	M.step_x = 10
	var/r2 = M.Move(M.loc, EAST, 24, 0)
	var/p2 = pm_pos(M)
	del(M)
	return "[r1]:[p1]|[r2]:[p2]"

// T8: Overhanging multi-tile movable: locs, bounds(), and tile-mover collision on overhang tile
/proc/t8()
	var/obj/pm_box/Big = new(locate(3, 3, 1))
	Big.bound_width = 64
	Big.bound_height = 32
	var/list/lcoords = list()
	for(var/turf/T in Big.locs)
		lcoords += "[T.x],[T.y]"
	var/obj/pm_log_mover/Tile = new(locate(4, 4, 1))
	Tile.log = list()
	var/in_bounds = (Big in bounds(locate(4, 3, 1)))
	var/r = Tile.Move(locate(4, 3, 1), SOUTH)
	var/b = jointext(Tile.log, ";")
	var/tp = pm_pos(Tile)
	del(Tile)
	del(Big)
	return "[jointext(lcoords, ";")]|b=[in_bounds]|r=[r]|tp=[tp]|[b]"

// T9: Hook ordering during pixel slide across turfs and overlapping another pixel mover
/proc/t9()
	var/list/L = list()
	var/turf/pm_log_turf/T1 = new(locate(6, 3, 1))
	var/turf/pm_log_turf/T2 = new(locate(7, 3, 1))
	T1.log = L
	T2.log = L
	var/obj/pm_log_obj/O = new(T2)
	O.log = L
	O.bound_width = 16
	O.bound_height = 16
	var/obj/pm_mover/M = new(T1)
	M.bound_width = 16
	M.bound_height = 16
	M.step_x = 12
	M.step_size = 16
	var/r1 = M.Move(T1, EAST, 24, 0)
	var/s1 = jointext(L, ";")
	L.Cut()
	var/r2 = M.Move(M.loc, WEST, 0, 0)
	var/s2 = jointext(L, ";")
	del(M)
	del(O)
	pm_clear(6, 3)
	pm_clear(7, 3)
	return "[r1]:[s1]|[r2]:[s2]"

// T10: TILE_MOVER snaps Move() offsets to whole tiles and ignores fractional step_x
/proc/t10()
	var/obj/pm_mover/M = new(locate(5, 5, 1))
	M.appearance_flags = TILE_MOVER
	M.step_x = 4.5
	var/sx_after = M.step_x
	var/r1 = M.Move(M.loc, EAST, 10, 0)
	var/p1 = pm_pos(M)
	del(M)
	return "sx=[sx_after]|[r1]:[p1]"

// T11: Non-zero bound_x/bound_y normalization and collision
/proc/t11()
	new /turf/pm_wall(locate(6, 6, 1))
	var/obj/pm_mover/M = new(locate(5, 6, 1))
	M.bound_x = 8
	M.bound_y = 8
	M.bound_width = 16
	M.bound_height = 16
	M.step_size = 24
	// Right edge starts at 8 + 16 = 24 -> 8px gap to wall at 32.
	var/r1 = M.Move(M.loc, EAST, 20, 0)
	var/p1 = pm_pos(M)
	// Move south across negative boundary: bound_y=8, step_y=-12 -> box_y=-4 -> y=5, box_y=28 -> step_y=20.
	var/r2 = M.Move(M.loc, SOUTH, M.step_x, -12)
	var/p2 = pm_pos(M)
	del(M)
	pm_clear(6, 6)
	return "[r1]:[p1]|[r2]:[p2]"

// T12: Jump (> max(step_size, tile_w)) rejects cleanly on obstacle without clipping, returns 1 on open jump
/proc/t12()
	new /turf/pm_wall(locate(7, 8, 1))
	var/obj/pm_log_mover/M = new(locate(5, 8, 1))
	M.log = list()
	M.bound_width = 16
	M.bound_height = 16
	M.step_size = 32
	var/r1 = M.Move(locate(7, 8, 1), EAST, 0, 0)
	var/p1 = pm_pos(M)
	var/r2 = M.Move(locate(8, 8, 1), EAST, 4, 0)
	var/p2 = pm_pos(M)
	var/b = jointext(M.log, ";")
	del(M)
	pm_clear(7, 8)
	return "[r1]:[p1]|[r2]:[p2]|[b]"

// Helper called >20 times so predecoding + field-site caches are hot when mutating bounds/step vars.
/proc/pm_set_bounds(obj/pm_box/B, bw, bh, sx, sy)
	B.bound_width = bw
	B.bound_height = bh
	B.step_x = sx
	B.step_y = sy

// T13: Hot field-site writes to bound_width, bound_height, step_x, step_y keep collision overhangs current
/proc/t13()
	var/obj/pm_box/B = new(locate(3, 3, 1))
	var/obj/pm_mover/Tile = new(locate(4, 4, 1))
	// Warm up pm_set_bounds past HOT=16 so predecoding and field_sites are active.
	for(var/i = 1 to 20)
		pm_set_bounds(B, 32, 32, 0, 0)
	// Grow bound_width to 64 -> overhangs (4, 3); Tile stepping into (4, 3) must collide.
	pm_set_bounds(B, 64, 32, 0, 0)
	var/r_grow = Tile.Move(locate(4, 3, 1), SOUTH)
	// Shrink back to 32 -> clears overhang; Tile stepping into (4, 3) must now succeed.
	pm_set_bounds(B, 32, 32, 0, 0)
	var/r_shrink = Tile.Move(locate(4, 3, 1), SOUTH)
	Tile.loc = locate(4, 4, 1)
	// Offset step_x to 16 -> overhangs (4, 3) again; Tile must collide.
	pm_set_bounds(B, 32, 32, 16, 0)
	var/r_step = Tile.Move(locate(4, 3, 1), SOUTH)
	// Offset bound_height to 64 with step_x=0 -> overhangs (3, 4); Tile moving west into (3, 4) must collide.
	pm_set_bounds(B, 32, 64, 0, 0)
	var/r_tall = Tile.Move(locate(3, 4, 1), WEST)
	// Dynamic .vars write shrinking bound_height back to 32 -> clears (3, 4) overhang.
	B.vars["bound_height"] = 32
	var/r_vars = Tile.Move(locate(3, 4, 1), WEST)
	del(Tile)
	del(B)
	return "grow=[r_grow]|shrink=[r_shrink]|step=[r_step]|tall=[r_tall]|vars=[r_vars]"
