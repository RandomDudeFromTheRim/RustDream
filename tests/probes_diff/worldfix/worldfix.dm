// turn(), isloc(), del of plain values, time2text Day and time-of-day values, ftime,
// fdel/fcopy on directories, file2text of a missing file, ~= on matrices and lists,
// splicetext on non-text, GetConfig/SetConfig "env", ispointer, locate(ref) in a container.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "worldfix probe"
	tick_lag = 1

/obj/thing
/mob/thing
/datum/thing

/proc/catch_name(code)
	try
		call(code)()
	catch(var/exception/e)
		return "err:[e.name]"
	return "ok"

// turn() over every direction and many angles.
/proc/t1()
	var/list/out = list()
	for(var/d in list(NORTH, NORTHEAST, EAST, SOUTHEAST, SOUTH, SOUTHWEST, WEST, NORTHWEST))
		var/list/row = list()
		for(var/a in list(0, 45, 90, 135, 180, 225, 270, 315, 360, -45, -90, -135, -180, -360, 405, -405, 720))
			row += "[turn(d, a)]"
		out += jointext(row, ",")
	return jointext(out, "|")

// Angles that are not multiples of 45 snap toward zero.
/proc/t2()
	var/list/out = list()
	for(var/a in list(1, 30, 44, 44.9, 46, 89, 91, 134, 136, -1, -30, -44, -46, -89, -91, 22.5, -22.5, 1000, -1000, 0.5))
		out += "[a]:[turn(NORTH, a)]/[turn(EAST, a)]"
	return jointext(out, ",")

// Invalid directions: the angle 0 returns the value; any other angle a random direction.
/proc/t3()
	var/list/dirs = list(1, 2, 4, 5, 6, 8, 9, 10)
	var/list/out = list()
	for(var/d in list(0, 3, 7, 11, 12, 15, 16, 32, 17, 255, -1, 1.5))
		var/z = turn(d, 0)
		var/ok = 1
		for(var/i = 1, i <= 16, i++)
			if(!(turn(d, 90) in dirs))
				ok = 0
		out += "[d]:[z]:[ok]"
	out += "null:[isnull(turn(null, 0))]:[isnull(turn(null, 90))]:[turn(null, 90)]"
	out += "1.5,90:[turn(1.5, 90)]"
	return jointext(out, ",")

// isloc() only for mob, obj, turf, area.
/proc/t4()
	var/obj/thing/o = new
	var/mob/thing/m = new
	var/area/a = new
	var/datum/thing/d = new
	var/image/i = image('worldfix.dm')
	var/r = "[isloc(o)][isloc(m)][isloc(a)][isloc(d)][isloc(list())][isloc(5)][isloc("x")][isloc(null)][isloc(world)][isloc(i)][isloc(/obj)][isloc(o, m)][isloc(o, d)]"
	del(o)
	del(m)
	del(d)
	return r

// del of values that are not objects.
/proc/del_num()
	del(5)
/proc/del_text()
	var/x = "abc"
	del(x)
/proc/del_null()
	var/n = null
	del(n)
/proc/del_list()
	var/list/L = list(1)
	del(L)
/proc/del_path()
	var/p = /obj
	del(p)
/proc/del_zero()
	var/z = 0
	del(z)
/proc/t5()
	return "[catch_name(/proc/del_num)]|[catch_name(/proc/del_text)]|[catch_name(/proc/del_null)]|[catch_name(/proc/del_list)]|[catch_name(/proc/del_path)]|[catch_name(/proc/del_zero)]"

// time2text "Day" and friends with an explicit zone of 0.
// Values below one week are an offset from today's UTC midnight, so their date is
// compared with today's date moved by the same number of days (the check stays
// independent of the day it runs); a week or more is an absolute time.
/proc/t6()
	var/list/out = list()
	for(var/k in list(864000, 864000 * 2, 864000 * 3, 864000 * 4, 864000 * 5, 864000 * 6))
		var/same = time2text(k + 36000, "Day, Month DD YYYY; DDD Mon", 0) == time2text(world.realtime + k, "Day, Month DD YYYY; DDD Mon", 0)
		out += "[same]; [time2text(k + 36000, "DAY; day; hh:mm:ss", 0)]"
	for(var/k in list(864000 * 7, 864000 * 400))
		out += time2text(k + 36000, "Day, Month DD YYYY; DDD Mon; DAY; day; hh:mm:ss", 0)
	return jointext(out, "|")

// time2text of small values (a time of day on the current date).
/proc/t7()
	var/today = time2text(world.realtime, "YYYY-MM-DD", 0)
	var/list/out = list()
	for(var/v in list(0, 1, 600, 36000, 863999, 864000, 864001, -1, 0.5))
		out += "[v]:[time2text(v, "hh:mm:ss", 0) == time2text(null, "hh:mm:ss", 0) ? "now" : time2text(v, "hh:mm:ss", 0)]:[time2text(v, "YYYY-MM-DD", 0) == today]:[time2text(v, "YYYY", 0)]"
	out += "null:[time2text(null, "YYYY", 0) == time2text(world.realtime, "YYYY", 0)]"
	out += "text:[time2text("abc", "YYYY", 0) == time2text(world.realtime, "YYYY", 0)]"
	return jointext(out, "|")

// ftime: modification and creation times as realtime values.
/proc/t8()
	fdel("ftime_probe.txt")
	text2file("x", "ftime_probe.txt")
	var/m = ftime("ftime_probe.txt")
	var/c = ftime("ftime_probe.txt", 1)
	var/r = "[isnum(m)]|[isnum(c)]|[abs(m - world.realtime) < 6000]|[abs(c - world.realtime) < 6000]|[round(m) == m]|[isnull(ftime("no_such_file.txt"))]|[ftime("no_such_file.txt") == -9466848000]|[isnum(ftime(file("ftime_probe.txt")))]"
	fdel("ftime_probe.txt")
	return r

// fdel on a directory.
/proc/t9()
	text2file("a", "fdel_probe/a.txt")
	text2file("b", "fdel_probe/sub/b.txt")
	var/r1 = fdel("fdel_probe/")
	var/after = "[fexists("fdel_probe/a.txt")][fexists("fdel_probe/sub/b.txt")][fexists("fdel_probe/")][fexists("fdel_probe")]"
	text2file("c", "fdel_probe2/c.txt")
	var/r2 = fdel("fdel_probe2")
	var/after2 = "[fexists("fdel_probe2/c.txt")][fexists("fdel_probe2/")]"
	fdel("fdel_probe2/")
	var/r3 = fdel("fdel_probe_none/")
	return "[r1]|[after]|[r2]|[after2]|[r3]"

// fcopy of a directory tree.
/proc/t10()
	fdel("fcopy_src/")
	fdel("fcopy_dst/")
	text2file("one", "fcopy_src/a.txt")
	text2file("two", "fcopy_src/sub/b.txt")
	var/r1 = fcopy("fcopy_src/", "fcopy_dst/")
	var/got = "[fexists("fcopy_dst/a.txt")][fexists("fcopy_dst/sub/b.txt")][findtext(file2text("fcopy_dst/sub/b.txt"), "two")]"
	var/r2 = fcopy("fcopy_src/a.txt", "fcopy_dst2/")
	var/got2 = "[fexists("fcopy_dst2/a.txt")][fexists("fcopy_dst2/")]"
	fdel("fcopy_src/")
	fdel("fcopy_dst/")
	fdel("fcopy_dst2/")
	fdel("fcopy_dst2")
	return "[r1]|[got]|[r2]|[got2]"

// file2text of a missing file.
/proc/t11()
	var/t = file2text("no_such_file_here.txt")
	return "[isnull(t)]|[istext(t)]|[length(t)]"

// ~= and ~! on matrices and lists.
/proc/t12()
	var/matrix/a = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/b = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/c = matrix(1, 2, 3, 4, 5, 7)
	var/obj/thing/o = new
	var/list/out = list()
	out += "[a ~= b][a ~! b][a ~= c][a ~! c][matrix() ~= matrix()][a ~= a]"
	out += "[list(1, 2) ~= list(1, 2)][list(1, 2) ~= list(2, 1)][list(1, 2) ~! list(1, 2)][list(1) ~= list(1, 2)]"
	out += "[list("a" = 1) ~= list("a" = 1)][list("a") ~= list("a" = 1)][list("a" = 1) ~= list("a" = 2)][list("a" = 1, "b" = 2) ~= list("b" = 2, "a" = 1)]"
	out += "[list(list(1)) ~= list(list(1))][list(o) ~= list(o)][list() ~= list()][list() ~= null][list(1) ~= 1]"
	out += "[1 ~= 1][1 ~= 2]["a" ~= "a"][null ~= 0][null ~= null][a ~= list(1, 2, 3, 4, 5, 6)]"
	del(o)
	return jointext(out, "|")

// splicetext on values that are not text.
/proc/splice_try(a, s, e, ins)
	try
		var/r = splicetext(a, s, e, ins)
		return "[isnull(r) ? "null" : "\"[r]\""]"
	catch(var/exception/x)
		return "err:[x.name]"
/proc/t13()
	return "[splice_try(null, 4, 5)]|[splice_try(null, 4, 5, "test")]|[splice_try(5, 1, 0, "")]|[splice_try(5, 1, 0, "x")]|[splice_try(null, 1, 0, "")]|[splice_try(list(), 1, 0, "y")]|[splice_try("", 1, 0, null)]"

// GetConfig/SetConfig on the environment.
/proc/t14()
	var/list/out = list()
	out += "[istext(world.GetConfig("env", "PATH"))]"
	out += "[isnull(world.GetConfig("env", "RUSTYOND_PROBE_NOT_SET_XYZ"))]"
	world.SetConfig("env", "RUSTYOND_PROBE_VAR", "abc")
	out += "[world.GetConfig("env", "RUSTYOND_PROBE_VAR")]"
	world.SetConfig("env", "RUSTYOND_PROBE_VAR", null)
	out += "[isnull(world.GetConfig("env", "RUSTYOND_PROBE_VAR"))]"
	world.SetConfig("env", "RUSTYOND_PROBE_VAR", "def")
	world.SetConfig("env", "RUSTYOND_PROBE_VAR", 5)
	out += "[isnull(world.GetConfig("env", "RUSTYOND_PROBE_VAR"))]:[world.GetConfig("env", "RUSTYOND_PROBE_VAR")]"
	var/g = world.GetConfig("env")
	out += "[isnull(g)][islist(g)][istext(g)]"
	return jointext(out, "|")

// ispointer on values that are not pointers (rustyond has no pointer values yet).
/proc/t15()
	var/x = 1
	var/list/L = list(1, 2)
	return "[ispointer(x)][ispointer(null)][ispointer(L)][ispointer("p")][ispointer(world)]"

// locate(ref) and locate(tag) in a list or an atom's contents.
/proc/t16()
	var/obj/thing/o = new
	var/obj/thing/o2 = new
	var/obj/thing/box = new
	var/obj/thing/inner = new(box)
	o.tag = "probe_tag_o"
	var/list/L = list(1, o, "x")
	var/list/out = list()
	var/bracket = "\[probe_tag_o]"
	var/plain = "probe_tag_o"
	var/rtext = ref(o)
	var/nothing = "nothing"
	var/xtext = "x"
	out += "[(locate(ref(o)) in L) == o][isnull((locate(ref(o2)) in L))][(locate(rtext) in L) == o]"
	out += "[(locate(plain) in L) == o][(locate(bracket) in L) == o][isnull((locate(nothing) in L))][isnull((locate(xtext) in L))]"
	out += "[(locate(ref(inner)) in box) == inner][isnull((locate(ref(o)) in box))][(locate(ref(inner)) in box.contents) == inner]"
	o.tag = null
	del(inner)
	del(box)
	del(o2)
	del(o)
	return jointext(out, "|")

// call_ext with a library that does not exist.
/proc/callext_missing()
	return call_ext("rustyond_no_such_library.dll", "nothing")()
/proc/t17()
	try
		var/r = callext_missing()
		return "value:[isnull(r)]:[r]"
	catch(var/exception/e)
		return "err:[e.name]"

// time2text thresholds: "now" for tiny values, a day offset below a week.
/proc/t18()
	var/today = time2text(world.realtime, "YYYY-MM-DD", 0)
	var/list/out = list()
	for(var/v in list(1.5, 2, 5, 9, 10, 11, 50, 100, 599, 6047999, 6048000, 6048001))
		out += "[v]:[time2text(v, "hh:mm:ss", 0) == time2text(null, "hh:mm:ss", 0)]:[time2text(v, "YYYY-MM-DD", 0) == today]:[time2text(v, "YYYY", 0)]"
	return jointext(out, "|")

// time2text with the machine's zone (no zone argument) for a time-of-day value.
/proc/t19()
	return "[time2text(36000, "hh:mm") == time2text(36000, "hh:mm", 0)]|[time2text(world.timeofday, "hh") == time2text(world.realtime, "hh")]"
