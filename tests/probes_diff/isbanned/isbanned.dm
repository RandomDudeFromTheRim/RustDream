/world
	name = "IsBanned Probe"
	hub = "BYOND/rustyond_isbanned_probe"
	tick_lag = 1

// Direct calls reach the built-in when the world has no IsBanned override.
/proc/t1()
	var/text = ""
	var/list/none = world.IsBanned("nobody", "127.0.0.1", "123", null)
	text += "none_null=[isnull(none)]|"
	var/list/other = world.IsBanned("IsBannedProbe!", "127.0.0.2", "456", null)
	text += "other_null=[isnull(other)]|other=[other]|"
	return text

/proc/t2()
	var/list/after = world.IsBanned("someoneelse", "203.0.113.7", "789", null)
	return "after_null=[isnull(after)]|after=[after]|"

/world/New()
	var/f = "oracle_isbanned.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	world.log << "ISBANNED_DONE"
