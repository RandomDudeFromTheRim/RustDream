/world
	name = "Savefile Write Probe"
	tick_lag = 1

/proc/t1()
	var/text = ""
	fdel("tmp_probe_save.sav")
	var/savefile/S = new /savefile("tmp_probe_save.sav")
	if (isnull(S))
		return "savefile=NULL|"
	text += "made|"

	S["real_name"] = "Marion Bowchiew"
	text += "wrote1|"
	text += "read1=[S["real_name"]]|"
	return text

/world/New()
	var/f = "oracle_savewrite.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "SAVEWRITE_DONE"
