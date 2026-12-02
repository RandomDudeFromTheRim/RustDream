/world
	name = "contents ownership probe"
	tick_lag = 1

var/global/contents_deleted = 0

/obj/contents_subject
	Del()
		contents_deleted++
		return ..()

/mob/contents_subject
	Del()
		contents_deleted++
		return ..()

/proc/hold_empty_contents(path)
	var/atom/movable/subject = new path
	var/list/view = subject.contents
	subject = null
	var/datum/force = new
	refcount(force)
	var/held = contents_deleted == 0 && !isnull(view) && view.len == 0
	view = null
	return held

/proc/t1()
	contents_deleted = 0
	var/held = hold_empty_contents(/obj/contents_subject)
	var/datum/force = new
	refcount(force)
	return "[held]:[contents_deleted]"

/proc/t2()
	contents_deleted = 0
	var/held = hold_empty_contents(/mob/contents_subject)
	var/datum/force = new
	refcount(force)
	return "[held]:[contents_deleted]"

/proc/t3()
	var/obj/subject = new
	var/a = refcount(subject)
	var/list/view = subject.contents
	var/b = refcount(subject)
	var/c = refcount(view)
	var/list/vars_view = subject.vars
	var/d = refcount(subject)
	return "[a],[b],[c],[d]:[view == subject.contents]:[view == vars_view]"

/proc/t4()
	var/obj/left = new
	var/obj/right = new
	var/list/view = left.contents
	var/obj/item = new(left)
	var/first = view.len == 1 && view[1] == item && (item in view)
	item.loc = right
	var/second = view.len == 0 && !(item in view)
	item.loc = left
	var/third = view.len == 1
	item.loc = null
	return "[first]:[second]:[third]:[view.len]"

/proc/t5()
	var/obj/owner = new
	var/list/view = owner.contents
	var/obj/a = new
	var/obj/b = new
	view.Add(a, a)
	view += b
	var/added = view.len == 2 && a.loc == owner && b.loc == owner
	var/removed = view.Remove(a)
	var/missing = view.Remove(a)
	view -= b
	return "[added]:[removed]:[missing]:[view.len]:[isnull(a.loc)]:[isnull(b.loc)]"

/proc/t6()
	var/obj/owner = new
	var/list/view = owner.contents
	var/obj/a = new(owner)
	var/list/copy = view.Copy()
	a.loc = null
	return "[view.len]:[copy.len]:[copy[1] == a]:[view == copy]"

/proc/t7()
	var/obj/owner = new
	var/list/view = owner.contents
	new /obj(owner)
	try
		view[1] = null
	catch(var/exception/e)
		return e.name
	return "no error"

/proc/t8()
	var/obj/owner = new
	var/list/view = owner.contents
	var/obj/a = new(owner)
	var/obj/b = new(owner)
	var/obj/c = new(owner)
	var/message = "no error"
	try
		view.len = 4
	catch(var/exception/e)
		message = e.name
	view.len = 1
	return "[message]:[view.len]:[a.loc == owner]:[isnull(b.loc)]:[isnull(c.loc)]"

/proc/t9()
	var/obj/owner = new
	var/list/view = owner.contents
	var/list/aliases = list(view)
	del(owner)
	return "[isnull(owner)]:[isnull(view)]:[isnull(aliases[1])]:[length(view)]"

/proc/t10()
	var/obj/owner = new
	var/list/view = owner.contents
	var/list/alias = view
	var/message = "no error"
	try
		del(view)
	catch(var/exception/e)
		message = e.name
	return "[isnull(owner)]:[isnull(view)]:[isnull(alias)]:[message]"

/proc/t11()
	var/obj/owner = new
	var/list/view = owner.contents
	var/mob/m1 = new(owner)
	m1.name = "m1"
	var/obj/o1 = new(owner)
	o1.name = "o1"
	var/mob/m2 = new(owner)
	m2.name = "m2"
	var/obj/o2 = new(owner)
	o2.name = "o2"
	var/list/names = list()
	for(var/atom/member in view)
		names += member.name
	return jointext(names, ",")

/proc/t12()
	var/turf/tile = locate(1,1,1)
	var/list/view = tile.contents
	var/before = view.len
	var/obj/item = new(tile)
	var/added = view.len == before + 1 && view.Find(item)
	view.Remove(item)
	return "[added]:[view.len == before]:[isnull(item.loc)]:[view == tile.contents]"

/proc/t13()
	var/obj/owner = new
	var/obj/a = new(owner)
	var/list/view = owner.contents
	var/list/plus = view + 42
	var/list/minus = view - a
	var/list/destination = list()
	destination += view
	return "[plus.len]:[plus[1] == a]:[plus[2]]:[minus.len]:[destination.len]:[destination[1] == a]:[view.len]"

/proc/t14()
	var/obj/owner = new
	var/list/view = owner.contents
	var/obj/a = new
	var/obj/b = new
	var/result = view.Insert(1, a, b)
	view.Cut(2)
	return "[result]:[view.len]:[a.loc == owner]:[isnull(b.loc)]"

/proc/t15()
	var/obj/owner = new
	var/list/view = owner.contents
	try
		view.Insert()
	catch(var/exception/e)
		return e.name
	return "no error"

/proc/t16()
	var/obj/owner = new
	var/list/view = owner.contents
	var/obj/a = new
	var/obj/b = new
	var/message = "no error"
	try
		view.Add(list(a, 42, b))
	catch(var/exception/e)
		message = e.name
	return "[message]:[view.len]:[a.loc == owner]:[isnull(b.loc)]"

/proc/t17()
	var/obj/owner = new
	var/obj/other = new
	var/list/view = owner.contents
	var/obj/a = new(owner)
	var/obj/b = new(other)
	var/removed = view.RemoveAll(a, a, b)
	return "[removed]:[view.len]:[isnull(a.loc)]:[b.loc == other]"

/proc/t18()
	var/obj/owner = new
	var/list/contents_view = owner.contents
	var/list/vars_view = owner.vars
	var/list/views = list(contents_view, vars_view)
	del(owner)
	return "[isnull(contents_view)]:[isnull(vars_view)]:[isnull(views[1])]:[isnull(views[2])]"

/proc/t19()
	var/obj/owner = new
	var/obj/a = new(owner)
	a.name = "a"
	var/obj/b = new(owner)
	b.name = "b"
	var/obj/c = new(owner)
	c.name = "c"
	var/obj/d = new
	d.name = "d"
	var/list/view = owner.contents
	var/result = view.Splice(2, 3, d)
	var/list/names = list()
	for(var/atom/member in view)
		names += member.name
	return "[result]:[jointext(names, ",")]:[isnull(b.loc)]"

/proc/t20()
	var/obj/owner = new
	var/list/view = owner.contents
	new /obj(owner)
	new /obj(owner)
	try
		view.Swap(1,2)
	catch(var/exception/e)
		return e.name
	return "no error"

/proc/t21()
	var/obj/owner = new
	var/obj/a = new(owner)
	var/obj/b = new(owner)
	var/obj/c = new(owner)
	var/list/view = owner.contents
	view &= list(b)
	return "[view.len]:[isnull(a.loc)]:[b.loc == owner]:[isnull(c.loc)]"

/proc/t22()
	var/obj/owner = new
	var/obj/a = new(owner)
	var/obj/b = new(owner)
	var/obj/c = new
	var/list/view = owner.contents
	view ^= list(b,c)
	return "[view.len]:[a.loc == owner]:[isnull(b.loc)]:[c.loc == owner]"

/proc/t23()
	var/obj/owner = new
	var/obj/a = new(owner)
	var/obj/b = new(owner)
	owner.contents &= list(b)
	return "[owner.contents.len]:[isnull(a.loc)]:[b.loc == owner]"

/proc/t24()
	var/obj/owner = new
	var/obj/a = new(owner)
	var/obj/b = new(owner)
	var/obj/c = new
	owner.contents ^= list(b,c)
	return "[owner.contents.len]:[a.loc == owner]:[isnull(b.loc)]:[c.loc == owner]"

/proc/t25()
	var/obj/owner = new
	var/list/view = owner.contents
	try
		var/value = view[0]
		return "value=[value]"
	catch(var/exception/e)
		return e.name

/proc/t26()
	var/obj/owner = new
	var/list/view = owner.contents
	try
		var/value = view["not a key"]
		return "value=[value]"
	catch(var/exception/e)
		return e.name

/proc/t27()
	var/list/results = list()
	for(var/list/bounds in list(list(1,0), list(0,0), list(3,2), list(-1,0), list(5,0), list(2,0)))
		var/obj/owner = new
		var/obj/a = new(owner)
		a.name = "a"
		var/obj/b = new(owner)
		b.name = "b"
		var/obj/c = new(owner)
		c.name = "c"
		var/obj/d = new
		d.name = "d"
		var/list/view = owner.contents
		var/message = "ok"
		try
			view.Splice(bounds[1], bounds[2], d)
		catch(var/exception/e)
			message = e.name
		var/list/names = list()
		for(var/atom/member in view)
			names += member.name
		results += "[message]:[jointext(names, ",")]"
	return jointext(results, "|")

/proc/t28()
	var/obj/owner = new
	var/obj/a = new(owner)
	var/obj/b = new(owner)
	var/obj/c = new(owner)
	var/list/view = owner.contents
	view.Splice(2,3)
	return "[view.len]:[a.loc == owner]:[isnull(b.loc)]:[c.loc == owner]"

/world/New()
	var/list/out = list()
	for(var/i in 1 to 28)
		out += "T[i]=[call("/proc/t[i]")()]"
	text2file(jointext(out, "\n"), "oracle_contentsroots.txt")
