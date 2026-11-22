/world
	name = "IsBanned Parent Probe"
	tick_lag = 1

// TG's override ends with `var/list/ban = ..()`; this covers that exact path.
/world/IsBanned(key, address, computer_id, type)
	var/list/b = ..()
	if (b)
		b["via"] = "parent"
	return b

/proc/t1()
	var/text = ""
	var/list/none = world.IsBanned("nobody", "127.0.0.1", "123", null)
	text += "none_null=[isnull(none)]|"
	var/list/other = world.IsBanned("ParentBanProbe", "127.0.0.2", "456", null)
	text += "other_null=[isnull(other)]|"
	return text

/proc/t2()
	var/list/after = world.IsBanned("someoneelse", "203.0.113.7", "789", null)
	return "after_null=[isnull(after)]|"

/world/New()
	var/f = "oracle_isbannedparent.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	world.log << "ISBANNEDPARENT_DONE"
