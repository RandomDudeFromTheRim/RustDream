/world/New()
	..()
	spawn(1)
		var/port = text2num(file2text("fixture_port.txt"))
		var/base = "http://127.0.0.1:[port]"
		var/list/got = list()
		for(var/route in list("/changing", "/changing", "/plain", "/plain"))
			var/list/reply = world.Export("[base][route]")
			var/content = islist(reply) ? reply["CONTENT"] : null
			got += content ? file2text(content) : "missing"
		text2file(jointext(got, "|"), "fixture_result.txt")
		shutdown()
