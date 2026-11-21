// Built-in datum types (/sound, /regex, /savefile, /database) are /datum
// children: datum procs dispatch on them and they read their own built-in vars.
/world
	name = "Builtin Datum Probe"
	tick_lag = 1

/datum/proc/probe_kind()
	return "datum"

/datum
	var/probe_var = 5

/proc/t1()
	var/sound/S = sound(null, repeat = 1)
	return "dispatch=[S.probe_kind()]|var=[S.probe_var]|isdatum=[istype(S, /datum)]|type=[S.type]|parent=[S.parent_type]"

/proc/t2()
	var/sound/S = new /sound()
	return "vol=[S.volume]|chan=[S.channel]|rep=[S.repeat]|freq=[S.frequency]|status=[S.status]|wait=[S.wait]|file=[isnull(S.file)]"

/proc/t3()
	var/regex/R = new /regex("a+")
	return "dispatch=[R.probe_kind()]|var=[R.probe_var]|type=[R.type]|name=[R.name]"

/proc/t4()
	var/sound/S = sound(null)
	return "hasvol=[("volume" in S.vars)]|hasprobe=[("probe_var" in S.vars)]|tag=[isnull(S.tag)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\n", "oracle_builtindatum.txt")
