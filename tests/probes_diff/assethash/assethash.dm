/world
	name = "Asset Hash Probe"
	tick_lag = 1

/proc/t1()
	var/text = ""
	// md5asfile over a real file in the working directory.
	var/f = "md5probe.txt"
	text2file("hello asset world\n", f)
	text += "fexists=[fexists(f)]|"
	text += "md5asfile=[md5asfile(f)]|"
	text += "len_md5asfile=[length("[md5asfile(f)]")]|"
	text += "md5=[md5(f)]|"
	text += "len_md5=[length("[md5(f)]")]|"
	// md5asfile on a resource value, as the asset cache passes it.
	text += "md5asfile_rsc=[md5asfile(file(f))]|"
	// fcopy_rsc, which the item does first when the value is not a file.
	text += "fcopy_rsc_isnull=[isnull(fcopy_rsc(file(f)))]|"
	fdel(f)
	return text

/world/New()
	var/f = "oracle_assethash.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "ASSETHASH_DONE"
