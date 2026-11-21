// mob/Login()'s default only acts on a mob that has a client: a clientless,
// locationless mob is neither placed nor given a stat object. (The placement
// scan itself needs a connected client; tests/live covers it.)
/world
	name = "Login Placement Probe"
	tick_lag = 1
	maxx = 6
	maxy = 6
	maxz = 1

/proc/t1()
	var/mob/M = new
	M.Login()
	return "clientless=[M.loc ? "[M.x],[M.y]" : "null"]"

/proc/t2()
	var/mob/M = new(locate(4, 4, 1))
	M.Login()
	return "hasloc=[M.x],[M.y]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_loginplace.txt")
