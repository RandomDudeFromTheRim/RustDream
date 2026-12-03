/world
	visibility = 0

var/global/initial_port = world.port
var/global/override_calls = 0

#ifdef OVERRIDE_OPEN_PORT
/world/OpenPort(port)
	override_calls++
	return ..()
#endif

/world/New()
	..()
	var/result = OpenPort(text2num(params["startup"]))
	text2file(json_encode(list("initial" = initial_port, "result" = result, "port" = port, "overrides" = override_calls)), "startup.json")

/world/Topic(query)
	var/list/request = params2list(query)
	var/result
	switch(request["mode"])
		if("read")
			return "[port]"
		if("number")
			result = OpenPort(text2num(request["port"]))
		if("text")
			result = OpenPort(request["port"])
		if("default")
			result = OpenPort()
		if("null")
			result = OpenPort(null)
		if("shutdown")
			spawn(1)
				shutdown()
			return "bye"
	if(request["reopen"])
		spawn(0)
			ReopenAfterTest(request["reopen"])
	return "[result]|[port]"

/world/proc/ReopenAfterTest(marker)
	for(var/attempt in 1 to 100)
		if(fexists(marker))
			var/result
			switch(marker)
				if("after_close")
					result = OpenPort()
				if("after_local")
					result = OpenPort(null)
				else
					result = OpenPort(0)
			text2file(json_encode(list("result" = result, "port" = port)), "[marker].json")
			return
		sleep(1)
