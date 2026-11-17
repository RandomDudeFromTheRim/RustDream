/proc/items(list/L)
	return "[length(L)]:[L.Join("|")]"

/proc/t1()
	return items(flist("tree/"))

/proc/t2()
	return "[items(flist("tree"))]/[items(flist("tree/a.txt"))]/[items(flist("missing/"))]/[items(flist("tree/empty/"))]"

/proc/t3()
	return "[items(flist("tree/*.txt"))]/[items(flist("tree/?.txt"))]/[items(flist("tree/*.TXT"))]/[items(flist("tree/a*"))]"

/proc/t4()
	var/list/L = flist("tree/")
	var/list/from_file = flist(file("tree/a.txt"))
	return "first_text=[istext(L[1])]|file_arg_root=[("tree/" in from_file)]|slash=[items(flist("tree\\sub\\"))]"

/proc/t5()
	return "[items(flist("tree/sub"))]/[items(flist("tree/.*/"))]/[items(flist("tree/a?.txt"))]/[items(flist("tree/?.png"))]/[items(flist("tree/s*"))]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_files.txt")
	text2file("T2=[t2()]\n", "oracle_files.txt")
	text2file("T3=[t3()]\n", "oracle_files.txt")
	text2file("T4=[t4()]\n", "oracle_files.txt")
	text2file("T5=[t5()]\n", "oracle_files.txt")
	world.log << "FILES_DONE"
