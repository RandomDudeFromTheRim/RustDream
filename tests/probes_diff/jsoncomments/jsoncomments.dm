// JSON comment flags and string boundaries
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "jsoncomments probe"
	tick_lag = 1

/proc/t1()
	return json_decode("/* before */ 17 // after")

/proc/t2()
	return json_decode("/* before */ 17", JSON_ALLOW_COMMENTS)

/proc/t3()
	return json_decode("/* before */ 17", JSON_ALLOW_COMMENTS | JSON_STRICT)

/proc/t4()
	return json_decode("/* disabled */ 17", 0)

/proc/t5()
	return json_decode("// disabled\n17", JSON_STRICT)

/proc/t6()
	var/list/value = json_decode("{\"url\":\"https://example.test/a/*b*/\",/* member */\"n\":3}")
	return "[value["url"]]|[value["n"]]"

/proc/t7()
	return json_decode("1/* separator */2")

/proc/t8()
	return json_decode("/* unterminated")

/proc/t9()
	var/list/value = json_decode("\[1,// line\n2,/* block\nline */3\]")
	return jointext(value, ",")

/proc/t10()
	return json_decode("\"escaped \\\" // still text\"")

/proc/t11()
	var/list/value = json_decode("/* Ж */ {\"unicode\":\"Ж\"}")
	return value["unicode"]

/proc/t12()
	try
		json_decode("  /* unfinished")
	catch(var/exception/e)
		// Native's unterminated-comment cursor can read beyond the terminator;
		// text after the error prefix is not stable input-derived data.
		return copytext(e.name, 1, length("json_decode error:") + 1)

/proc/t13()
	return "[JSON_STRICT],[JSON_ALLOW_COMMENTS]"

/proc/t14()
	return json_decode("not_json", JSON_STRICT)

/proc/t15()
	return json_decode("", JSON_STRICT)
