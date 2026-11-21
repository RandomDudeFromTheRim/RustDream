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
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\nT11=[t11()]\nT12=[t12()]\nT13=[t13()]\nT14=[t14()]\n", "oracle_builtindatum.txt")

// Type, parent_type and vars for the other built-in datums.
/proc/t5()
	var/savefile/F = new
	var/regex/R = regex("b")
	var/matrix/M = matrix()
	var/database/D = new
	var/generator/G = generator("num", 0, 1)
	return "[F.type]|[F.parent_type]|[R.type]|[R.parent_type]|[M.type]|[M.parent_type]|[D.type]|[D.parent_type]|[G.type]|[G.parent_type]"

/proc/t6()
	var/savefile/F = new
	var/regex/R = regex("b")
	var/matrix/M = matrix()
	var/database/D = new
	var/generator/G = generator("num", 0, 1)
	return "[("cd" in F.vars)]|[("name" in R.vars)]|[("a" in M.vars)]|[("probe_var" in D.vars)]|[("type" in G.vars)]|[istype(S2(), /datum)]"

/proc/S2()
	return sound(null)

/proc/t7()
	var/sound/S = sound(null)
	var/list/names = list()
	for (var/v in S.vars)
		names += v
	return names.Join(",")

/proc/t8()
	var/matrix/M = matrix()
	var/list/names = list()
	for (var/v in M.vars)
		names += v
	return names.Join(",")

/datum/bd_child

/proc/t9()
	var/datum/bd_child/c = new
	var/obj/o = new
	var/datum/d = new
	return "[c.parent_type]|[o.parent_type]|[d.parent_type]|[d.type]"

/proc/varnames(datum/D)
	var/list/names = list()
	for (var/v in D.vars)
		names += v
	return names.Join(",")

/proc/t10()
	var/savefile/F = new
	return varnames(F)

/proc/t11()
	return varnames(regex("x"))

/proc/t12()
	var/database/D = new
	return varnames(D)

/proc/t13()
	return varnames(generator("num", 0, 1))

/proc/t14()
	var/sound/S = sound(null)
	S.volume = 40
	return "[S.vars["volume"]]|[S.vars.len]|[S.vars["type"]]"
