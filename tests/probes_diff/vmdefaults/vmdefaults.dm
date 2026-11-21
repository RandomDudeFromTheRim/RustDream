/world
	name = "VM Defaults Probe"
	tick_lag = 1
	view = "15x15"

/proc/vars_of(atom/A)
	var/text = ""
	text += "dir=[A.dir]|layer=[A.layer]|plane=[A.plane]|alpha=[A.alpha]|"
	text += "invis=[A.invisibility]|dens=[A.density]|opac=[A.opacity]|lum=[A.luminosity]|"
	text += "px=[A.pixel_x]|py=[A.pixel_y]|pz=[A.pixel_z]|mo=[A.mouse_opacity]|"
	text += "name=[A.name]|icon=[A.icon]|istate=[A.icon_state]|gender=[A.gender]|"
	return text

/proc/movable_vars_of(atom/movable/A)
	var/text = vars_of(A)
	text += "gs=[A.glide_size]|step=[A.step_size]|sx=[A.step_x]|sy=[A.step_y]|"
	text += "bw=[A.bound_width]|bh=[A.bound_height]|bx=[A.bound_x]|by=[A.bound_y]|"
	text += "bounds=[A.bounds]|am=[A.animate_movement]|"
	return text

/proc/t1()
	return "obj=[movable_vars_of(new /obj)]|mob=[movable_vars_of(new /mob)]|"

/proc/t2()
	return "area=[vars_of(new /area)]|"

// world.view is a compile-time constant; "15x15" reads back normalized.
/proc/t3()
	return "wv=[world.view]|"

// new on a verb typepath with a real atom location appends it to verbs.
/datum/vtest
	var/arg
	verb/ping()
		return 1

/proc/t4()
	var/mob/M = new
	var/p = /datum/vtest/verb/ping
	var/v = new p(M)
	return "newverb_isnull=[isnull(v)]|newverb=[v]|type=[v?.type]|verbs_len=[M.verbs.len]|same=[v == p]|"

/proc/t5()
	var/text = ""
	var/list/S = splittext(null, "x")
	text += "null_len=[S.len]|"
	var/list/E = splittext("", "x")
	text += "empty_len=[E.len]|"
	var/list/N = splittext("abc", "x")
	text += "nomatch_len=[N.len]|"
	return text

/world/New()
	var/f = "oracle_vmdefaults.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	text2file("T3=[t3()]\n", f)
	text2file("T4=[t4()]\n", f)
	text2file("T5=[t5()]\n", f)
	world.log << "VMDEFAULTS_DONE"
