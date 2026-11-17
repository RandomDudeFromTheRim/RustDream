// Spatial tests run independently via --exec. The same procs run in /world/New.
/world
	view = 1

/turf/floor
/turf/wall
	density = 1
	opacity = 1
/area/test
/area/test/other
/obj/marker
/obj/marker/a
/obj/marker/b
/obj/marker/c
/obj/marker/d

/proc/pos(atom/a)
	if(isnull(a))
		return "-"
	return "[a.x],[a.y],[a.z]"

// get_turf is a game helper in projects that implement it in DM.
/proc/turf_of(atom/a)
	while(a && !isturf(a))
		a = a.loc
	return a

/proc/item_id(atom/a)
	if(isturf(a))
		return pos(a)
	if(istype(a, /area/test/other))
		return "other"
	if(isarea(a))
		return "area"
	if(istype(a, /obj/marker/a))
		return "A"
	if(istype(a, /obj/marker/b))
		return "B"
	if(istype(a, /obj/marker/c))
		return "C"
	if(istype(a, /obj/marker/d))
		return "D"
	return "?"

/proc/ids(list/items)
	var/s = ""
	for(var/atom/a in items)
		s += "[item_id(a)];"
	return s

/proc/t1()
	var/turf/t = locate(2, 2, 1)
	var/turf/w = locate(3, 2, 1)
	var/turf/u = locate(2, 2, 2)
	return "[pos(t)]/[isarea(t.loc)]/[istype(w, /turf/wall)]/[pos(u)]/[pos(locate(0, 1, 1))]/[pos(locate(7, 1, 1))]/[pos(locate(1, 1, 3))]/[pos(locate(2.8, 2.8, 1))]"

/proc/t2()
	var/turf/t = locate(2, 2, 1)
	var/obj/box = new /obj/marker/a(t)
	var/obj/child = new /obj/marker/b(box)
	var/obj/loose = new /obj/marker/c
	var/result = "[pos(box)]/[pos(child)]/[pos(loose)]/[box.loc == t]/[child.loc == box]/[turf_of(child) == t]/[isnull(loose.loc)]"
	del(child)
	del(box)
	del(loose)
	return result

/proc/t3()
	var/turf/t = locate(2, 2, 1)
	var/turf/edge = locate(1, 1, 1)
	var/turf/u = locate(2, 2, 2)
	return "[pos(get_step(t, NORTHEAST))]/[pos(get_step(edge, SOUTHWEST))]/[pos(get_step(t, UP))]/[pos(get_step(u, DOWN))]/[pos(get_step(t, DOWN))]/[pos(get_step(t, 0))]/[pos(get_step(t, NORTH|SOUTH))]/[pos(get_step(t, NORTH|UP))]"

/proc/t4()
	var/turf/t = locate(2, 2, 1)
	var/turf/far = locate(4, 3, 1)
	var/turf/u = locate(4, 3, 2)
	var/turf/edge = locate(1, 1, 1)
	var/obj/a = new /obj/marker/a(t)
	var/result = "[pos(get_step_to(t, far))]/[pos(get_step_to(t, far, 2))]/[pos(get_step_to(t, t))]/[pos(get_step_to(t, u))]/[pos(get_step_to(t, locate(3,2,1)))]/[pos(get_step_to(t, far, 1))]/[pos(get_step_towards(t, far))]/[pos(get_step_towards(t, t))]/[pos(get_step_towards(t, u))]/[pos(get_step_away(t, far))]/[pos(get_step_away(t, far, 2))]/[pos(get_step_away(edge, far))]/[get_dist(t,get_step_away(t,t)) == 1]/[pos(get_step_to(a, far))]/[pos(get_step_to(a, locate(3,3,1))) ]/[pos(get_step_to(a, locate(3,3,1),1))]/[pos(get_step_to(a, a))]/[pos(get_step_to(a, u))]/[pos(get_step_away(t, far, 1))]/[pos(get_step_to(t, locate(2,3,1))) ]"
	del(a)
	return result

/proc/t5()
	var/turf/t = locate(2, 2, 1)
	var/turf/edge = locate(1, 1, 1)
	var/obj/loose = new /obj/marker/a
	var/valid_center = 1
	var/valid_edge = 1
	var/edge_neighbors = 0
	for(var/i = 1, i <= 64, i++)
		var/turf/r = get_step_rand(t)
		var/turf/e = get_step_rand(edge)
		if(!r || get_dist(t, r) != 1 || r.z != t.z)
			valid_center = 0
		// At an edge a random direction can return null, or a neighboring turf.
		if(e)
			edge_neighbors++
			if(get_dist(edge, e) != 1 || e.z != edge.z)
				valid_edge = 0
	var/result = "[valid_center]/[valid_edge]/[edge_neighbors > 0]/[pos(get_step_rand(loose))]"
	del(loose)
	return result

/proc/t6()
	var/turf/t = locate(2, 2, 1)
	var/turf/far = locate(4, 3, 1)
	var/turf/u = locate(4, 3, 2)
	var/turf/above = locate(2, 2, 2)
	var/obj/loose = new /obj/marker/a
	var/obj/on_tile = new /obj/marker/a(t)
	var/result = "[get_dist(t,t)]/[get_dist(t,on_tile)]/[get_dist(t,far)]/[get_dist(t,u)]/[get_dist(t,above)]/[get_dist(t,loose) > 1000]/[get_dist(loose,loose)]/[get_dir(t,t)]/[get_dir(t,far)]/[get_dir(t,u)]/[get_dir(t,above)]/[get_dir(above,t)]/[get_dir(t,loose)]"
	del(loose)
	del(on_tile)
	return result

/proc/t7()
	var/turf/t = locate(2, 2, 1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(t)
	var/obj/c = new /obj/marker/c(a)
	var/obj/d = new /obj/marker/d(locate(3, 3, 1))
	var/result = "[ids(range(1, t))]/[ids(orange(1, t))]/[ids(orange(1, a))]/[ids(range(0, a))]/[ids(orange(0, a))]"
	del(c)
	del(b)
	del(a)
	del(d)
	return result

/proc/t8()
	var/turf/t = locate(2, 2, 1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(t)
	var/obj/c = new /obj/marker/c(a)
	var/turf/far = locate(1, 3, 2)
	var/result = "[ids(block(t, far))]/[ids(block(2, 2, 1, 1, 3, 2))]/[ids(block(a, a))]/[ids(block(null, t))]"
	del(c)
	del(b)
	del(a)
	return result

/proc/t9()
	var/turf/t = locate(2, 2, 1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(a)
	var/start = ids(range(0, t))
	a.loc = locate(1, 3, 2)
	var/moved = "[pos(a)]/[pos(b)]/[ids(range(0, t))]/[ids(range(0, a))]"
	b.loc = t
	var/released = ids(range(0, t))
	a.loc = null
	var/result = "[start]/[moved]/[released]/[pos(a)]/[isnull(a.loc)]"
	del(b)
	del(a)
	return result

/proc/t10()
	var/turf/t = locate(2, 2, 1)
	var/obj/a = new /obj/marker/a(t)
	var/s = ""
	for(var/i in range(1, t))
		s += "[item_id(i)];"
	s += "/"
	for(var/obj/i in orange(1, a))
		s += "[item_id(i)];"
	s += "/"
	for(var/turf/i in block(1, 2, 1, 2, 3, 2))
		s += "[item_id(i)];"
	s += "/"
	for(var/i in block(t, locate(1, 3, 1)))
		s += "[item_id(i)];"
	var/result = s
	del(a)
	return result

/proc/t11()
	var/turf/t = locate(2, 2, 1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(locate(4, 2, 1))
	var/obj/c = new /obj/marker/c(locate(3, 2, 1))
	var/s = "[ids(view(2, a))]/[ids(oview(2, a))]/"
	for(var/obj/i in view(2, a))
		s += "[item_id(i)];"
	s += "/"
	for(var/obj/i in oview(2, a))
		s += "[item_id(i)];"
	var/result = s
	del(a)
	del(b)
	del(c)
	return result

/proc/t12()
	var/turf/t = locate(2, 2, 1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(t)
	var/obj/c = new /obj/marker/c(t)
	var/start = ids(range(0, t))
	b.loc = t
	var/same = ids(range(0, t))
	b.loc = locate(1, 3, 1)
	b.loc = t
	var/back = ids(range(0, t))
	del(c)
	var/result = "[start]/[same]/[back]/[ids(range(0, t))]"
	del(b)
	del(a)
	return result

/proc/t13()
	var/turf/t = locate(3,3,1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(a)
	var/obj/c = new /obj/marker/c(b)
	var/obj/loose = new /obj/marker/d
	var/result = "[ids(range(1,t))]/[ids(range(a,1))]/[ids(range(a))]/[ids(range(-1,a))]/[ids(range(0,b))]/[ids(range(0,loose))]/[pos(get_step(b,NORTH))]/[get_dist(b,t)]/[get_dir(b,locate(4,3,1))]/[ids(block(t,t))]/[ids(block(a,t))]"
	del(c)
	del(b)
	del(a)
	del(loose)
	return result

/proc/t14()
	var/turf/t = locate(2,2,1)
	var/obj/a = new /obj/marker/a(t)
	var/result = "[t.loc == locate(2,2,2).loc]/[locate(1,3,1).loc != t.loc]/[pos(t.loc)]/[pos(get_step(t,EAST|WEST))]/[pos(get_step(t,NORTH|SOUTH|EAST))]/[pos(get_step(t,UP|DOWN))]/[pos(get_step(a,NORTH))]"
	del(a)
	return result

/proc/t15()
	var/turf/t = locate(2,2,1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(t)
	var/mob/m = new(t)
	var/turf/w = locate(3,2,1)
	var/turf/far = locate(5,2,1)
	var/turf/other_z = locate(4,3,2)
	var/turf/detour = get_step_to(m,far)
	var/valid_detour = detour == locate(3,1,1) || detour == locate(3,3,1)
	var/result = "[pos(get_step_to(a,w))]/[pos(get_step_to(a,far))]/[pos(get_step_to(a,far,2))]/[pos(get_step_to(a,far,3))]/[pos(get_step_to(a,t))]/[pos(get_step_to(a,other_z))]/[valid_detour]/[pos(get_step_to(a,locate(2,4,1)))]/[get_dist(a,get_step_away(a,b)) == 1]/[get_dist(null,t)]/[get_dist(t,null)]/[get_dist(null,null)]/[get_dist(a,other_z)]/[get_dir(a,other_z)]"
	del(m)
	del(a)
	del(b)
	return result

/proc/t16()
	var/turf/t = locate(2,2,1)
	var/turf/edge = locate(1,1,1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(t)
	var/obj/c = new /obj/marker/c(a)
	var/obj/d = new /obj/marker/d(a)
	var/s = "[ids(range(0,a))]/[ids(orange(0,a))]/[ids(range(0,c))]/[ids(orange(0,c))]/[ids(range(0,t.loc))]/[ids(orange(0,t.loc))]/[ids(range(0,null))]/[ids(range(1,edge))]/[ids(range(2,t))]/[ids(view(3,a))]"
	del(a)
	s += "/[isnull(c)]/[isnull(d)]/[ids(range(0,t))]"
	del(b)
	del(c)
	del(d)
	return s

/proc/t17()
	var/turf/t = locate(2,3,1)
	var/obj/a = new /obj/marker/a(t)
	var/obj/b = new /obj/marker/b(t)
	var/obj/c = new /obj/marker/c(a)
	var/obj/d = new /obj/marker/d(c)
	var/result = "[ids(range(0,a))]/[ids(range(0,c))]/[ids(orange(0,c))]/[ids(range(1,c))]/[ids(range(1,d))]/[ids(range(0,locate(1,3,1).loc))]/[pos(get_step_to(a,locate(5,4,1)))]/[pos(get_step_to(a,locate(5,5,1)))]/[pos(get_step_to(a,locate(5,3,1)))]/[pos(get_step_to(a,locate(5,3,1),1))]/[pos(get_step_to(a,locate(5,3,1),2))]"
	del(a)
	del(b)
	del(c)
	del(d)
	return result

/world/New()
	var/f = "oracle_spatial.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	text2file("T3=[t3()]\n", f)
	text2file("T4=[t4()]\n", f)
	text2file("T5=[t5()]\n", f)
	text2file("T6=[t6()]\n", f)
	text2file("T7=[t7()]\n", f)
	text2file("T8=[t8()]\n", f)
	text2file("T9=[t9()]\n", f)
	text2file("T10=[t10()]\n", f)
	text2file("T11=[t11()]\n", f)
	text2file("T12=[t12()]\n", f)
	text2file("T13=[t13()]\n", f)
	text2file("T14=[t14()]\n", f)
	text2file("T15=[t15()]\n", f)
	text2file("T16=[t16()]\n", f)
	text2file("T17=[t17()]\n", f)
	world.log << "SPATIAL_DONE"

