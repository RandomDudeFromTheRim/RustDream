/proc/t1()
	var/regex/r = regex("\\d+", "g")
	var/p1 = r.Find("a11b222c")
	r.next = 1
	var/p2 = r.Find("a11b222c")
	var/p3 = r.Find("a11b222c", 1)
	return "[p1]|[p2]|[p3]"

/proc/t2()
	var/regex/r = regex("x", "g")
	r.Find("xx..x")
	r.next = 4
	var/forward = r.Find("xx..x")
	r.next = null
	var/rewind = r.Find("xx..x")
	r.next = 5
	var/new_text = r.Find("xx")
	return "[forward]|[rewind]|[new_text]"

/proc/t3()
	var/regex/r = regex("x", "g")
	r.Find_char("éxx")
	r.next = 2
	return "[r.Find_char("éxx")]|[r.next]"
