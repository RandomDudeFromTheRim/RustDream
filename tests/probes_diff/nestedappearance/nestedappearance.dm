/proc/t1()
	var/mutable_appearance/p = new
	var/mutable_appearance/c = new
	c.plane = 7
	p.overlays += c
	p.underlays += c
	var/list/top = p.overlays
	var/list/bottom = p.underlays
	var/snapshot = p.appearance
	c.plane = 8
	return "[top == p.overlays],[bottom == p.underlays]|[top[1] == c],[bottom[1] == c]|[p.overlays[1]:plane],[p.underlays[1]:plane],[snapshot:overlays[1]:plane]"

/proc/t2()
	var/mutable_appearance/p = new
	var/mutable_appearance/c = new
	var/mutable_appearance/g = new
	g.plane = -2
	c.underlays += g
	p.overlays += c
	var/list/out = list()
	for(var/offset in list(0, -25, 0, 25, -25, 25))
		var/snap = p.appearance
		var/old = snap:overlays[1]
		var/mutable_appearance/next = new(old)
		next.plane = offset
		p.overlays -= old
		p.overlays += next
		out += "[p.overlays.len],[p.overlays[1]:plane],[p.overlays[1]:underlays.len]"
	return jointext(out, "|")

/proc/t3()
	var/mutable_appearance/p = new
	var/mutable_appearance/c = new
	p.overlays += c
	var/mutable_appearance/q = new
	q.appearance = p
	var/list/saved = p.overlays
	var/a = p.appearance
	var/again = p.appearance
	q.overlays.Cut()
	return "[saved == p.overlays]|[a == again]|[p.overlays[1] == c.appearance]|[q.overlays.len],[a:overlays.len],[p.overlays.len]"

/obj/proc/check_snapshot(value)
	overlays += "base"
	value:overlays |= "extra"
	return "[value:appearance == value]|[overlays.len]|[value:overlays.len]|[overlays.Remove("base")]|[overlays.len]"

/proc/t4()
	var/obj/o = new
	var/mutable_appearance/p = new
	p.overlays += "first"
	return o.check_snapshot(p.appearance)

/proc/t5()
	var/mutable_appearance/p = new
	p.overlays += p
	var/snap = p.appearance
	return "[p.overlays.len]|[snap:overlays.len]"

/proc/t6()
	var/obj/o = new
	var/mutable_appearance/c = new
	c.plane = 7
	o.overlays += c
	o.underlays += c
	var/list/plain = o.overlays.Copy()
	return "[c in o.overlays],[c in o.underlays],[c in plain],[o.overlays.Find(c)]"

/proc/t7()
	var/image/i = new
	var/mutable_appearance/c = new(i)
	var/mutable_appearance/p = new
	p.screen_loc = "2,3"
	p.density = 1
	i.appearance = p
	return "[c.mouse_drop_pointer]|[i.screen_loc],[i.density]"
