var/global/view_owner_weak = ""
var/global/view_owner_deleted = 0

/obj/view_owner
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

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]", "oracle_viewroots.txt")
