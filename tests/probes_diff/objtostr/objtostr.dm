/world
	name = "Object To Text Probe"
	tick_lag = 1

/atom/movable/thing
	name = "a test object"

/datum/plain
	var/x = 1

/proc/t1()
	var/atom/movable/thing = new()
	var/atom/movable/plain = new()
	var/datum/plain/d = new()
	var/text = ""
	text += "named=[thing]|"
	text += "plain=[plain]|"
	text += "datum=[d]|"
	text += "len=[length("[thing]")]|"
	del(thing)
	del(plain)
	del(d)
	return text

/world/New()
	var/f = "oracle_objtostr.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "OBJTOSTR_DONE"
