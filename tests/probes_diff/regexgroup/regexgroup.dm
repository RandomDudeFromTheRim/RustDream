/world
	name = "Regex Group Probe"
	tick_lag = 1

/proc/t1()
	var/text = ""
	var/regex/R = regex("(a)(b)(c)")
	text += "find=[R.Find("xxabcyy")]|"
	text += "index=[R.index]|"
	text += "g1=[R.group[1]]|"
	text += "g2=[R.group[2]]|"
	text += "g3=[R.group[3]]|"
	return text

/proc/t2()
	var/text = ""
	var/regex/R = regex("(?P<first>a)(b)")
	R.Find("zzab")
	text += "named=[R.group["first"]]|"
	text += "len=[R.group.len]|"
	return text

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_regexgroup.txt")
	world.log << "REGEXGROUP DONE"
	del src
