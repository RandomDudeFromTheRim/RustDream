// Second parity-fix batch: appearance clamps, animate argument handling/dir,
// get_steps_to and the Bump group swap. The map is moveprobe's 12x12 open block.

/area/moveprobe
	icon = null

/turf/open/moveprobe
	icon = null

/turf/blocked/moveprobe
	icon = null
	density = 1

/mob/moveprobe
	icon = null

/proc/t1()
	var/mob/M = new()
	M.alpha = 300
	M.pixel_x = 40000
	M.pixel_y = -40000
	M.pixel_w = 1.9
	M.maptext_width = -1
	M.maptext_height = 70000
	M.maptext_x = 2.7
	M.invisibility = 200
	M.infra_luminosity = -200
	var/a = M.alpha
	var/px = M.pixel_x
	var/py = M.pixel_y
	var/pw = M.pixel_w
	var/mw = M.maptext_width
	var/mh = M.maptext_height
	var/mx = M.maptext_x
	var/iv = M.invisibility
	var/il = M.infra_luminosity
	M.alpha = null
	var/an = M.alpha
	var/anul = isnull(M.alpha)
	M.dir = 300
	var/d1 = M.dir
	var/mob/N = new()
	var/d2 = N.dir
	N.dir = 0
	var/d3 = N.dir
	N.alpha = "x"
	var/ax = N.alpha
	return "[a]|[px]|[py]|[pw]|[mw]|[mh]|[mx]|[iv]|[il]|[an]|[anul]|[d1]|[d2]|[d3]|[ax]"

/proc/t2()
	var/mob/O = new()
	O.alpha = 100
	animate(O, alpha = 3, time = 5, loop = 1, easing = 0, ANIMATION_RELATIVE)
	var/r1 = O.alpha
	var/mob/P = new()
	animate(P, alpha = 2000, pixel_x = 40000, pixel_y = -40000, maptext_width = -1, maptext_height = 70000, maptext_x = 2.7, invisibility = 200, infra_luminosity = -200)
	return "[r1]|[P.alpha]|[P.pixel_x]|[P.pixel_y]|[P.maptext_width]|[P.maptext_height]|[P.maptext_x]|[P.invisibility]|[P.infra_luminosity]"

/proc/t3()
	var/mob/O = new()
	var/out
	try
		animate(O, loop = 2)
		out = "ok"
	catch(var/exception/e1)
		out = e1.name
	var/out2
	try
		animate(O, loop = 0)
		out2 = "ok"
	catch(var/exception/e2)
		out2 = e2.name
	var/out3
	try
		animate(O, loop = 2, flags = ANIMATION_PARALLEL)
		out3 = "ok"
	catch(var/exception/e3)
		out3 = e3.name
	return "[out]|[out2]|[out3]"

/proc/t5()
	var/mob/A = new()
	var/d0 = A.dir
	A.dir = 0
	var/d1 = A.dir
	A.dir = 300
	var/d2 = A.dir
	A.dir = 200
	var/d3 = A.dir
	var/mob/B = new()
	B.dir = 255
	animate(B, dir = 0, time = 5)
	var/d4 = B.dir
	var/mob/C = new()
	C.dir = 255
	animate(C, dir = 200, alpha = 1)
	var/d5 = C.dir
	var/mob/D = new()
	D.dir = 255
	animate(D, dir = 0, alpha = 1)
	var/d6 = D.dir
	return "[d0]|[d1]|[d2]|[d3]|[d4]|[d5]|[d6]"

/proc/t6()
	var/turf/T1 = locate(5, 5, 1)
	var/turf/T2 = locate(8, 5, 1)
	var/mob/moveprobe/M = new(T1)
	var/list/L = get_steps_to(M, T2)
	var/n = islist(L) ? length(L) : -1
	var/f = (islist(L) && length(L)) ? L[1] : -1
	var/list/E = get_steps_to(M, T1)
	var/n2 = isnull(E) ? -1 : length(E)
	del(M)
	return "[n]|[f]|[n2]"

/proc/t7()
	var/mob/moveprobe/A = new(locate(2, 10, 1))
	var/mob/moveprobe/B = new(locate(5, 10, 1))
	A.density = 1
	B.density = 1
	B.group += A
	A.Move(B.loc)
	var/a = "[A.x],[A.y]"
	var/b = "[B.x],[B.y]"
	del(A)
	del(B)
	return "[a]|[b]"
