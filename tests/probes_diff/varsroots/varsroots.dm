// Owner-backed vars view lifetime, counts and invalidation
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "varsroots probe"
	tick_lag = 1

/proc/t1()
	root_deleted = 0
	var/held = root_hold_view()
	var/datum/force = new
	refcount(force)
	return "[held]:[root_deleted]"

var/global/root_deleted = 0
var/global/list/global_view
var/global/datum/view_box/global_box

/datum/view_subject
	var/marker = 17
	Del()
		root_deleted++
		return ..()

/datum/view_box
	var/list/view

/proc/root_hold_view()
	var/datum/view_subject/subject = new
	var/list/view = subject.vars
	subject = null
	var/datum/force = new
	refcount(force)
	var/held = !root_deleted && view["marker"] == 17
	view = null
	return held

/proc/t2()
	var/datum/view_subject/subject = new
	var/a = refcount(subject)
	var/list/view = subject.vars
	var/b = refcount(subject)
	var/c = refcount(view)
	var/list/holder = list(view)
	var/d = refcount(subject)
	view = null
	var/e = refcount(subject)
	holder = null
	var/f = refcount(subject)
	return "[a],[b],[c],[d],[e],[f]"

/proc/t3()
	var/datum/view_subject/subject = new
	var/list/view = subject.vars
	var/list/aliases = list(view)
	var/datum/view_box/box = new
	box.view = view
	del(subject)
	return "[isnull(view)]:[isnull(aliases[1])]:[isnull(box.view)]:[length(view)]"

/proc/root_build_heap()
	var/datum/view_subject/subject = new
	global_box = new
	global_box.view = subject.vars

/proc/root_clear_heap()
	global_box.view = null
	global_box = null

/proc/t4()
	root_deleted = 0
	root_build_heap()
	var/datum/force = new
	refcount(force)
	var/held = !root_deleted
	root_clear_heap()
	refcount(force)
	return "[held]:[root_deleted]"

/proc/root_build_global()
	var/datum/view_subject/subject = new
	global_view = subject.vars

/proc/root_clear_global()
	global_view = null

/proc/t5()
	root_deleted = 0
	root_build_global()
	var/datum/force = new
	refcount(force)
	var/held = !root_deleted
	root_clear_global()
	refcount(force)
	return "[held]:[root_deleted]"

/proc/t6()
	var/datum/view_subject/subject = new
	var/list/view = subject.vars
	return "[view == subject.vars]:[view["vars"] == view]"

/proc/t7()
	var/datum/view_subject/subject = new
	var/list/view = subject.vars
	var/list/alias = view
	var/message = "none"
	try
		del(view)
	catch(var/exception/e)
		message = e.name
	return "[isnull(subject)]:[isnull(view)]:[isnull(alias)]:[message]"

/obj/view_subject
	var/marker = 17
	Del()
		root_deleted++
		return ..()

/image/view_subject
	var/marker = 17
	Del()
		root_deleted++
		return ..()

/proc/root_hold_type(path)
	var/subject = new path
	var/list/view = subject:vars
	subject = null
	var/datum/force = new
	refcount(force)
	var/held = !root_deleted && view["marker"] == 17
	view = null
	return held

/proc/t8()
	root_deleted = 0
	var/held = root_hold_type(/obj/view_subject)
	var/datum/force = new
	refcount(force)
	return "[held]:[root_deleted]"

/proc/t9()
	root_deleted = 0
	var/held = root_hold_type(/image/view_subject)
	var/datum/force = new
	refcount(force)
	return "[held]:[root_deleted]"

/proc/t10()
	var/obj/container = new
	var/obj/view_subject/child = new(container)
	var/list/view = child.vars
	del(container)
	return "[isnull(child)]:[isnull(view)]"

var/global/view_resume_held = 0

/proc/view_resume_start()
	root_deleted = 0
	view_resume_held = 0
	var/datum/view_subject/subject = new
	var/list/view = subject.vars
	subject = null
	sleep(1)
	var/datum/force = new
	refcount(force)
	view_resume_held = !root_deleted && view["marker"] == 17
	view = null
	return ""

/proc/view_resume_tick()
	return ""

/proc/t11()
	return "[view_resume_held]:[root_deleted]"

/world/New()
	var/list/out = list()
	for(var/i in 1 to 10)
		out += "T[i]=[call("/proc/t[i]")()]"
	view_resume_start()
	out += "T11=[t11()]"
	text2file(jointext(out, "\n"), "oracle_varsroots.txt")
