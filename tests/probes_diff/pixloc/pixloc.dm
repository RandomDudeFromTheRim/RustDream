/world
	maxx = 5
	maxy = 5
	maxz = 2

/proc/info(pixloc/p)
	var/turf/t = p.loc
	return "[p]|[p.x],[p.y],[p.z]|[t.x],[t.y]|[p.step_x],[p.step_y]|[p.type]"

/proc/t1()
	var/pixloc/p = pixloc(34, 65, 2)
	var/pixloc/q = pixloc(p)
	return "[info(p)]|[p == q]|[p ~= q]"

/proc/t2()
	var/pixloc/p = pixloc(locate(2,2,1), -3, 35)
	var/start = info(p)
	p.x = 0
	p.y = 165
	p.z = 2
	return "[start]/[info(p)]"

/proc/t3()
	var/obj/o = new(locate(2,2,1))
	o.bound_x = 3
	o.bound_y = 5
	o.bound_width = 16
	o.bound_height = 12
	return "[info(pixloc(o))]/[info(bound_pixloc(o, NORTHEAST))]/[info(o.pixloc)]"

/proc/t4()
	var/pixloc/p = pixloc(1,1,1)
	p.loc = locate(2,2,1)
	p.step_x = 34
	p.step_y = -2
	return "[info(p)]/[info(pixloc(p, vector(1,2)))]"

/world/New()
	var/f = "oracle_pixloc.txt"
	text2file("T1=[t1()]\n",f)
	text2file("T2=[t2()]\n",f)
	text2file("T3=[t3()]\n",f)
	text2file("T4=[t4()]\n",f)
