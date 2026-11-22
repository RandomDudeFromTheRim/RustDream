// sound() with named and positional arguments: the vars of the /sound it makes.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "soundargs probe"

/proc/t1()
	var/sound/S = sound(null, repeat = 0, wait = 0, channel = 7)
	return "[isnull(S.file)],[S.repeat],[S.wait],[S.channel]"

/proc/t2()
	var/sound/S = sound(null, FALSE, FALSE, 3, 50)
	return "[S.repeat],[S.wait],[S.channel],[S.volume]"

/proc/t3()
	var/sound/S = sound(volume = 40, channel = 2)
	return "[isnull(S.file)],[S.volume],[S.channel],[S.file]"

/proc/t4()
	var/sound/S = new(null, 1, channel = 9)
	return "[S.repeat],[S.channel]"
