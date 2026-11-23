// Read-only built-in var writes, write coercions and engine defaults.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Map (builtinwrites.dmm): 4x4x1 of /turf in /area, with /area/sub on
// x 2..3, y 2..3 and one /obj/mapped at (3,3,1).

/world
	name = "builtinwrites probe"
	tick_lag = 1
	maxx = 4
	maxy = 4
	maxz = 1

/area/sub
/area/corner
/obj/mapped
/datum/plain
/mobile
/mob/probe

// One write, reported as ok or as the runtime error text.
#define W(label, stmt) try { stmt; out += "[label]=ok" } catch(_e) { out += "[label]=[_e.name]" }

// Datum read-only vars.
/proc/t1()
	var/list/out = list()
	var/_u
	var/exception/_e
	var/datum/plain/D = new
	W("vars", D.vars["vars"] = list())
	W("parent_type", D.vars["parent_type"] = /datum)
	W("tag", _u = D; _u:tag = "x")
	return jointext(out, "|")

// Atom read-only vars on obj and turf.
/proc/t2()
	var/list/out = list()
	var/_u
	var/exception/_e
	var/obj/O = new
	W("o_type", O.vars["type"] = /obj)
	W("o_verbs", _u = O; _u:verbs = list())
	W("o_locs", O.vars["locs"] = list())
	var/turf/T = locate(1, 1, 1)
	W("t_loc", _u = T; _u:loc = null)
	W("t_x", _u = T; _u:x = 2)
	W("t_y", _u = T; _u:y = 2)
	W("t_z", _u = T; _u:z = 1)
	W("t_screen_loc", _u = T; _u:screen_loc = "1,1")
	out += "t_at=[T.x],[T.y],[T.z]|t_area=[T.loc]"
	var/area/A = locate(/area/sub)
	W("a_loc", _u = A; _u:loc = null)
	W("a_x", _u = A; _u:x = 1)
	var/mob/M = new
	W("m_group", _u = M; _u:group = list())
	W("m_locs", M.vars["locs"] = list())
	return jointext(out, "|")

// World read-only vars.
/proc/t3()
	var/list/out = list()
	var/_u
	var/exception/_e
	W("cpu", world.vars["cpu"] = 5)
	W("realtime", world.vars["realtime"] = 5)
	W("loop_checks", _u = world; _u:loop_checks = 0)
	W("port", world.vars["port"] = 5)
	W("byond_version", world.vars["byond_version"] = 5)
	W("byond_build", world.vars["byond_build"] = 5)
	W("system_type", world.vars["system_type"] = "x")
	W("timeofday", world.vars["timeofday"] = 5)
	W("internet_address", _u = world; _u:internet_address = "x")
	W("host", world.vars["host"] = "x")
	W("icon_size", world.vars["icon_size"] = 64)
	W("map_format", world.vars["map_format"] = 0)
	W("reachable", world.vars["reachable"] = 1)
	W("timezone", world.vars["timezone"] = 1)
	W("movement_mode", world.vars["movement_mode"] = 1)
	W("turf", world.vars["turf"] = /turf)
	W("area", world.vars["area"] = /area)
	W("tick_usage", world.vars["tick_usage"] = 1)
	W("map_cpu", world.vars["map_cpu"] = 1)
	W("address", world.vars["address"] = "x")
	return jointext(out, "|")

// Appearance values are static.
/proc/t4()
	var/list/out = list()
	var/_u
	var/exception/_e
	var/obj/O = new
	O.icon_state = "before"
	var/A = O.appearance
	W("ap_icon_state", _u = A; _u:icon_state = "after")
	out += "o_state=[O.icon_state]"
	return jointext(out, "|")

// alist len.
/proc/t5()
	var/list/out = list()
	var/_u
	var/exception/_e
	var/alist/L = alist("a" = 1, "b" = 2)
	W("alist_len2", _u = L; _u:len = 2)
	out += "len=[length(L)]"
	W("alist_len0", _u = L; _u:len = 0)
	out += "len=[length(L)]"
	return jointext(out, "|")

// Engine defaults of atom vars.
/proc/t6()
	var/obj/O = new
	var/turf/T = locate(1, 1, 1)
	var/area/A = locate(/area/sub)
	var/list/out = list()
	for (var/atom/X in list(O, T, A))
		out += "mw=[X.maptext_width],mh=[X.maptext_height],af=[X.appearance_flags],bm=[X.blend_mode],il=[X.infra_luminosity],pw=[X.pixel_w],mx=[X.maptext_x],my=[X.maptext_y],ov=[X.override],mdz=[X.mouse_drop_zone],iw=[X:icon_w],iz=[X:icon_z]"
	return jointext(out, "|")

// Mob defaults and empty special lists.
/proc/t7()
	var/mob/M = new
	var/obj/O = new
	var/turf/T = locate(1, 1, 1)
	. = "sid=[M.see_in_dark]|sinv=[M.see_invisible]|sight=[M.sight]|sinf=[M.see_infrared]"
	. += "|group=[islist(M.group)]:[length(M.group)]"
	. += "|o_vc=[islist(O.vis_contents)]:[length(O.vis_contents)]|o_vl=[islist(O.vis_locs)]:[length(O.vis_locs)]"
	. += "|t_vc=[islist(T.vis_contents)]|t_vl=[islist(T.vis_locs)]|m_vc=[islist(M.vis_contents)]"

// Flag-bit atom vars.
/proc/t8()
	var/obj/O = new
	O.density = "yes"
	O.opacity = 5
	O.override = 2
	O.mouse_drop_zone = "a"
	. = "dens=[O.density]|opac=[O.opacity]|ov=[O.override]|mdz=[O.mouse_drop_zone]"
	O.density = 0
	O.opacity = null
	. += "|dens0=[O.density]|opac0=[isnull(O.opacity) ? "null" : O.opacity]"

// gender
/proc/t9()
	var/list/out = list()
	var/_u
	var/exception/_e
	var/obj/O = new
	W("male", _u = O; _u:gender = "male")
	out += "g=[O.gender]"
	W("plural", _u = O; _u:gender = PLURAL)
	W("foo", _u = O; _u:gender = "foo")
	out += "g=[O.gender]"
	W("num", _u = O; _u:gender = 5)
	out += "g=[O.gender]"
	W("null", _u = O; _u:gender = null)
	out += "g=[isnull(O.gender) ? "null" : O.gender]"
	return jointext(out, "|")

// Text-only atom vars.
/proc/t10()
	var/obj/O = new
	O.name = 5
	O.desc = 6
	O.suffix = 7
	O.text = 8
	O.icon_state = 9
	O.maptext = 10
	. = "name=[isnull(O.name)]|desc=[isnull(O.desc)]|suffix=[isnull(O.suffix)]|text=[isnull(O.text)]|icon_state=[isnull(O.icon_state)]|maptext=[isnull(O.maptext)]"
	O.name = /obj
	. += "|name_path=[isnull(O.name)]"
	O.name = "ok"
	. += "|name_text=[O.name]"

// World built-in constants and vars membership.
/proc/t11()
	var/list/out = list()
	out += "bv=[world.byond_version]"
	out += "bb=[world.byond_build]"
	out += "cpu=[isnum(world.cpu)]"
	out += "mcpu=[isnum(world.map_cpu)]"
	out += "mm=[world.movement_mode]"
	out += "vis=[world.visibility]"
	out += "ver=[world.version]"
	out += "so=[world.sleep_offline]"
	out += "lc=[world.loop_checks]"
	out += "gs=[world.game_state]"
	out += "tz=[isnum(world.timezone)]"
	for (var/name in list("byond_version", "byond_build", "cpu", "map_cpu", "movement_mode", "visibility", "version", "sleep_offline", "loop_checks", "cache_lifespan", "game_state", "timezone", "tick_usage", "fps", "address", "executor", "domain", "hub", "status"))
		out += "[name]:[(name in world.vars) ? 1 : 0]"
	return jointext(out, "|")

// world.time and tick_lag writes.
/proc/t12()
	var/old = world.time
	world.time = old + 50
	. = "time_moved=[world.time - old]"
	world.time = old
	world.tick_lag = 0
	. += "|tl0=[world.tick_lag]|fps=[world.fps]"
	world.tick_lag = 1

// /vector len and size.
/proc/t13()
	var/list/out = list()
	var/_u
	var/exception/_e
	var/vector/V = vector(3, 4)
	out += "len2=[V.len]"
	var/vector/V3 = vector(1, 2, 2)
	out += "len3=[V3.len]"
	V.size = 10
	out += "scaled=[V.x],[V.y]"
	var/vector/Z = vector(0, 0)
	Z.size = 5
	out += "zero=[Z.x],[Z.y]"
	W("len3w", _u = V; _u:len = 3)
	out += "after=[V.len],[V.z]"
	W("len4", _u = V; _u:len = 4)
	W("len1", _u = V; _u:len = 1)
	return jointext(out, "|")

// area x/y/z: its turf with the lowest z, then y, then x.
/proc/t14()
	var/area/A = locate(/area/sub)
	var/area/W = locate(/area) in world
	return "sub=[A.x],[A.y],[A.z]|world_area=[W.x],[W.y],[W.z]"

// A top-level /mobile is a datum, not a mob.
/proc/t15()
	var/datum/D = new /mobile
	return "ismob=[ismob(D)]|isdatum=[istype(D, /datum)]|ismovable=[ismovable(D)]"

// world.timezone (local offset in hours) and timeofday (local time of day).
/proc/t16()
	// timeofday is GMT: its hour is the UTC hour of realtime (checked, not printed, so the
	// oracle does not depend on when it runs).
	return "tz=[world.timezone]|hour=[round(world.timeofday / 36000) == text2num(time2text(world.realtime, "hh", 0))]|range=[world.timeofday >= 0 && world.timeofday < 864000]"

// vis_flags exists on movables and turfs only.
/proc/t17()
	var/obj/O = new
	var/turf/T = locate(1, 1, 1)
	return "o=[O.vis_flags]|t=[T.vis_flags]"

// Area coordinates in more shapes.
/proc/t18()
	var/list/out = list()
	for (var/area/A in list(locate(/area), locate(/area/sub), locate(/area/corner)))
		var/turf/first
		for (var/turf/T in A)
			first = T
			break
		out += "[A.type]=[isnull(A.x) ? "null" : A.x],[isnull(A.y) ? "null" : A.y],[isnull(A.z) ? "null" : A.z]:first=[first ? "[first.x],[first.y]" : "none"]"
	return jointext(out, "|")

// timeofday is GMT: its hour matches time2text's GMT hour.
/proc/t19()
	return "match=[round(world.timeofday / 36000) == text2num(time2text(world.realtime, "hh", 0))]"

// An area inherits atom's spatial vars: loc reads null, x/y/z read its turfs'.
/proc/t20()
	var/area/A = locate(/area/sub)
	var/area/W = locate(/area) in world
	return "loc=[isnull(A.loc)],[isnull(W.loc)]|coord=[A.x],[A.y],[A.z]|vars=[isnull(A.vars["loc"])],[A.vars["x"]],[A.vars["y"]],[A.vars["z"]]|has=[("loc" in A.vars)],[("x" in A.vars)]"
