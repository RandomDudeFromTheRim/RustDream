// verbs lists: inherited, added, removed; proc settings
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Verb dispatch checks `src.verbs`, so these pin what that list holds.

/world
	name = "verbaccess probe"
	tick_lag = 1
	maxx = 3
	maxy = 3
	maxz = 1

/mob/verb/base_verb()
	set src = usr
/mob/sub/verb/sub_verb()
	set src in view(1)
/mob/sub/deeper/verb/deep_verb()
	set instant = 1
/obj/verb/obj_verb()
/obj/thing/verb/thing_verb()
	set src in oview(2)
/client/verb/client_verb()
/proc/extra_verb()
	set name = "Extra"

/proc/names(list/L)
	var/list/out = list()
	for (var/v in L)
		out += "[v]"
	// DD iterates a verbs list newest-first; rustyond stores it oldest-first
	// (a known gap, see RUNTIME-STATUS). Membership is what dispatch checks.
	return jointext(sortList(out), ",")

/proc/sortList(list/L)
	for (var/i = 1; i <= L.len; i++)
		for (var/j = i + 1; j <= L.len; j++)
			if (sorttext(L[i], L[j]) < 0)
				L.Swap(i, j)
	return L

/proc/t1()
	var/mob/m = new
	return names(m.verbs)

/proc/t2()
	var/mob/sub/m = new
	return names(m.verbs)

/proc/t3()
	var/mob/sub/deeper/m = new
	return names(m.verbs)

/proc/t4()
	var/obj/thing/o = new
	return names(o.verbs)

/proc/t5()
	var/mob/sub/m = new
	m.verbs += /proc/extra_verb
	m.verbs -= /mob/verb/base_verb
	return names(m.verbs)

/proc/t6()
	var/mob/sub/a = new
	var/mob/sub/b = new
	a.verbs -= /mob/sub/verb/sub_verb
	return "[a.verbs.len]|[b.verbs.len]"

/proc/t7()
	var/mob/m = new
	return "[length(m.verbs)]|[islist(m.verbs)]"
