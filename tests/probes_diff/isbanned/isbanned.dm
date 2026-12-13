/world
	name = "IsBanned Probe"
	hub = "RustDream.ConfigProbe763"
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

/proc/configure_probe_bans()
	world.SetConfig("APP/ban", "zzrustdreamprobe763", "reason=probe&message=one+two&extra=yes")
	world.SetConfig("APP/ban", "192.0.2.79", "reason=address")
	return 1

/proc/t3()
	var/k = "zzrustdreamprobe763"
	var/stored = world.GetConfig("ban", k)
	var/list/b = world.IsBanned("ZZRustDreamProbe763!", "192.0.2.78", "951763", null)
	world.SetConfig("APP/ban", k, null)
	var/list/after = world.IsBanned(k,"192.0.2.78","951763",null)
	return "hub=[world.hub]|stored=[!!stored]|reason=[b?["reason"]]|message=[b?["message"]]|extra=[b?["extra"]]|immediate=[isnull(after) ? "null" : "list[length(after)]"]|removed=[isnull(world.GetConfig("ban",k))]"

/proc/t4()
	var/k = "192.0.2.79"
	var/list/b = world.IsBanned("zzrustdreamprobe764", k, "951764", null)
	world.SetConfig("APP/ban", k, null)
	return "address=[b?["reason"]]"

/proc/t5()
	return isnull(world.IsBanned("zzrustdreamprobe763","192.0.2.78","951763",null))

/world/New()
	var/f = "oracle_isbanned.txt"
	text2file("T1=[t1()]\n", f)
	text2file("T2=[t2()]\n", f)
	configure_probe_bans()
	sleep(2)
	text2file("T3=[t3()]\n", f)
	text2file("T4=[t4()]\n", f)
	sleep(2)
	text2file("T5=[t5()]\n", f)
	world.log << "ISBANNED_DONE"
