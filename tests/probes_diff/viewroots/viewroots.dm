var/global/view_owner_weak = ""
var/global/view_owner_deleted = 0

/obj/view_owner
	var/list/held
	Del()
		view_owner_deleted++
		return ..()

/proc/owner_view(kind)
	var/obj/view_owner/owner = new
	view_owner_weak = "\ref[owner]"
	switch(kind)
		if(1)
			return owner.overlays
		if(2)
			return owner.underlays
		if(3)
			return owner.verbs
		if(4)
			return owner.vis_contents
		if(5)
			return owner.vis_locs
		if(6)
			return owner.filters

/proc/check_owner_view(kind)
	view_owner_deleted = 0
	var/list/view = owner_view(kind)
	var/alive = istype(locate(view_owner_weak), /obj/view_owner)
	return "[alive]:[view_owner_deleted]:[islist(view)]"

/proc/t1()
	return check_owner_view(1)
/proc/t2()
	return check_owner_view(2)
/proc/t3()
	return check_owner_view(3)
/proc/t4()
	return check_owner_view(4)
/proc/t5()
	return check_owner_view(5)
/proc/t6()
	return check_owner_view(6)

/proc/held_view(obj/owner, kind)
	switch(kind)
		if(1)
			return owner.overlays
		if(2)
			return owner.underlays
		if(3)
			return owner.verbs
		if(4)
			return owner.vis_contents
		if(5)
			return owner.vis_locs

/proc/deleted_view(kind)
	var/obj/view_owner/owner = new
	var/list/view = held_view(owner, kind)
	del owner
	return "[isnull(view)]:[islist(view)]:[length(view)]"

/proc/t7()
	return deleted_view(1)
/proc/t8()
	return deleted_view(2)
/proc/t9()
	return deleted_view(3)
/proc/t10()
	return deleted_view(4)
/proc/t11()
	return deleted_view(5)

/proc/t12()
	var/obj/view_owner/owner = new
	var/list/view = owner.overlays
	owner.overlays = list("first")
	var/first = "[view == owner.overlays]:[view.len]:[view[1]:icon_state]"
	owner.overlays = list("second", "third")
	var/second = "[view.len]:[view[1]:icon_state]"
	owner.overlays = view
	return "[first]|[second]|[view.len]:[view[2]:icon_state]"

/proc/verb_entry()
	return 1

/proc/t13()
	var/obj/view_owner/owner = new
	var/list/view = owner.verbs
	owner.verbs = list(/proc/verb_entry)
	var/first = "[view == owner.verbs]:[view.len]:[/proc/verb_entry in view]"
	owner.verbs = view
	owner.verbs = null
	return "[first]|[view.len]"

/proc/drop_view(kind)
	var/list/view = owner_view(kind)
	var/alive = istype(locate(view_owner_weak), /obj/view_owner)
	view = null
	return alive

/proc/t14()
	var/list/results = list()
	for(var/kind = 1 to 5)
		view_owner_deleted = 0
		var/alive = drop_view(kind)
		var/datum/force = new
		refcount(force)
		results += "[alive]:[view_owner_deleted]"
	return jointext(results, "|")

/proc/t15()
	var/obj/view_owner/owner = new
	var/start = refcount(owner)
	var/list/over = owner.overlays
	var/with_over = refcount(owner)
	var/list/under = owner.underlays
	var/with_under = refcount(owner)
	var/list/vis = owner.vis_contents
	var/with_vis = refcount(owner)
	var/list/verbs = owner.verbs
	var/with_verbs = refcount(owner)
	return "[with_over-start]:[with_under-with_over]:[with_vis-with_under]:[with_verbs-with_vis]:[refcount(over)==refcount(owner)]"

/proc/make_view_cycle()
	var/obj/view_owner/owner = new
	view_owner_weak = "\ref[owner]"
	owner.held = owner.overlays

/proc/t16()
	view_owner_deleted = 0
	make_view_cycle()
	var/datum/force = new
	refcount(force)
	var/obj/view_owner/owner = locate(view_owner_weak)
	var/alive = istype(owner)
	del owner
	return "[alive]:[view_owner_deleted]"

/proc/t17()
	var/obj/view_owner/owner = new
	var/list/view = owner.verbs
	owner.verbs += /proc/verb_entry
	var/first = "[view == owner.verbs]:[view.len]:[/proc/verb_entry in view]"
	owner.verbs.Cut()
	return "[first]|[view.len]"

/proc/t18()
	var/obj/view_owner/owner = new
	var/list/view = owner.underlays
	owner.underlays = list("a", "b")
	owner.underlays = view
	return "[view == owner.underlays]:[view.len]:[view[2]:icon_state]"

/proc/nonobj_view(path, kind)
	var/owner = new path
	view_owner_weak = "\ref[owner]"
	return held_view(owner, kind)

/proc/check_nonobj(path, count)
	var/list/results = list()
	for(var/kind = 1 to count)
		var/list/view = nonobj_view(path, kind)
		var/owner = locate(view_owner_weak)
		results += "[istype(owner, path)]:[islist(view)]"
		del owner
	return jointext(results, "|")

/proc/t19()
	return check_nonobj(/mob, 5)
/proc/t20()
	return check_nonobj(/image, 4)

/proc/vars_overlay_view()
	var/obj/view_owner/owner = new
	view_owner_weak = "\ref[owner]"
	return owner.vars["overlays"]

/proc/t21()
	var/list/view = vars_overlay_view()
	return "[istype(locate(view_owner_weak), /obj/view_owner)]:[islist(view)]:[length(view)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\nT11=[t11()]\nT12=[t12()]\nT13=[t13()]\nT14=[t14()]\nT15=[t15()]\nT16=[t16()]\nT17=[t17()]\nT18=[t18()]\nT19=[t19()]\nT20=[t20()]\nT21=[t21()]", "oracle_viewroots.txt")
