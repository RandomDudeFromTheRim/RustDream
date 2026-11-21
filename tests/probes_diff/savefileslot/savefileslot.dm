// F["k"] << x and F["k"] >> v bind the slot only for that statement; a plain read
// of F["k"] must not redirect a later << somewhere else into the savefile.
/proc/t1()
	var/savefile/F = new
	F["a"] << "orig"
	var/v = F["a"]
	var/list/L = list()
	L << "hi"
	var/w
	F["a"] >> w
	return "[w]|[v]|[L.len]"

/proc/t2()
	var/savefile/F = new
	F["n"] << 5
	var/x = F["n"]
	var/y
	F["n"] >> y
	F["m"] << x + 1
	var/z
	F["m"] >> z
	return "[x]|[y]|[z]"

/proc/t3()
	var/savefile/F = new
	F["a"] << 1
	var/r = F["a"]
	world.log << "logline"
	var/w
	F["a"] >> w
	return "[r]|[w]"

/proc/t4()
	var/matrix/M = matrix()
	var/v = M.vars["a"]
	var/savefile/F = new
	F["k"] << "keep"
	var/list/L = list()
	L << "x"
	var/w
	F["k"] >> w
	return "[v]|[w]"

/proc/t5()
	var/savefile/F = new
	F["x"] = 3
	var/a = F["x"]
	F["y"] << F["x"]
	var/b
	F["y"] >> b
	return "[a]|[b]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\n", "oracle_savefileslot.txt")
