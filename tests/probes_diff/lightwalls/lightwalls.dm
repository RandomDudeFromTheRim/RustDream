/world
	name = "x"
	tick_lag = 1

/turf/floor
/area/dark
	luminosity = 0
/obj/block
	opacity = 1
/obj/lamp

var/list/made = list()

/proc/mk(type, x, y)
	var/atom/movable/a = new type(locate(x, y, 1))
	made += a
	return a

/proc/cleanup()
	for (var/atom/movable/a in made)
		a.loc = null
		del(a)
	made = list()

// # seen floor, . unseen floor, W seen wall, w unseen wall; centre (cx,7), r 5.
/proc/grid(list/L, cx)
	var/s = ""
	for (var/y = 12; y >= 2; y--)
		for (var/x = cx - 5; x <= cx + 5; x++)
			var/turf/t = locate(x, y, 1)
			if (!t)
				s += " "
				continue
			var/wall = locate(/obj/block) in t
			if (t in L)
				s += wall ? "W" : "#"
			else
				s += wall ? "w" : "."
		s += "|"
	return s

/proc/scene(cx, lx, ly, lum, list/walls)
	for (var/i = 1; i < walls.len; i += 2)
		mk(/obj/block, walls[i], walls[i + 1])
	var/obj/lamp/l = mk(/obj/lamp, lx, ly)
	l.luminosity = lum
	var/r = grid(view(5, locate(cx, 7, 1)), cx)
	cleanup()
	return r

/proc/t1()
	var/area/A = locate(7, 7, 1).loc
	A.luminosity = 0
	return scene(7, 10, 7, 3, list())
/proc/t2()
	return scene(7, 10, 7, 3, list(9, 7))
/proc/t3()
	return scene(7, 10, 7, 3, list(9, 9))
/proc/t4()
	return scene(7, 10, 10, 3, list(9, 9))
/proc/t5()
	return scene(7, 7, 7, 4, list(9, 7, 9, 9, 10, 8))
/proc/t6()
	return scene(7, 4, 7, 3, list(5, 7))
/proc/t7()
	return scene(11, 10, 7, 3, list(9, 6, 9, 7, 9, 8))
/proc/t8()
	return scene(7, 10, 7, 3, list(9, 6, 9, 7, 9, 8))
/proc/t9()
	return scene(7, 10, 7, 4, list(9, 7))
/proc/t10()
	return scene(7, 10, 7, 3, list(10, 8))
/proc/t11()
	return scene(7, 10, 7, 3, list(8, 7))
/proc/t12()
	return scene(7, 10, 7, 5, list(9, 6, 9, 7, 9, 8))
