// link/ftp/run/winclone/winshow/sound output with no client
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// With no client connected nothing reaches the wire; these pin which
// arguments DD accepts and which raise a runtime error.

/world
	name = "clientui probe"
	tick_lag = 1

/proc/attempt(n)
	try
		switch(n)
			if(1) world << link("byond://?src=1")
			if(2) world << ftp(5)
			if(3) world << run(list())
			if(4) world << ftp("no_such_file.txt", "x.txt")
			if(5) world << run(null)
			if(6) winclone(null, "window", "clone")
			if(7) winshow(null, "window", 0)
			if(8)
				var/sound/S = sound(null)
				S.pan = 50
				S.environment = list(1, 2)
				S.echo = list()
				S.params = list("on-end" = ".x")
				world << S
			if(9) winclone(world, "window", "clone")
			if(10) winshow(world, "window")
			if(11) world << link(null)
			if(12) world << ftp(null)
		return "ok"
	catch(var/exception/e)
		return "error: [e.name]"

/proc/t1()
	return attempt(1)
/proc/t2()
	return attempt(2)
/proc/t3()
	return attempt(3)
/proc/t4()
	return attempt(4)
/proc/t5()
	return attempt(5)
/proc/t6()
	return attempt(6)
/proc/t7()
	return attempt(7)
/proc/t8()
	return attempt(8)
/proc/t9()
	return attempt(9)
/proc/t10()
	return attempt(10)
/proc/t11()
	return attempt(11)
/proc/t12()
	return attempt(12)
