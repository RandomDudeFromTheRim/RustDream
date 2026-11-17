/world/New()
	var/list/L = build()
	world.log << "build=[L.len]"
	var/v = lookup(L)
	world.log << "lookup=[v] expect=1"
	var/r = runprobe()
	world.log << "runprobe=[r] expect=7"
	del(src)
