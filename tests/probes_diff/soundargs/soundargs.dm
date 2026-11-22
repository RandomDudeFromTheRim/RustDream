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

/proc/sound_file_shape(sound/S)
	return "text=[istext(S.file)];file=[isfile(S.file)];null=[isnull(S.file)];path=[S.file]"

/proc/t5()
	return sound_file_shape(sound("tone.wav"))

/proc/t6()
	return sound_file_shape(sound(file("tone.wav")))

/proc/t7()
	var/sound/S = sound()
	S.file = "tone.wav"
	return sound_file_shape(S)

/proc/t8()
	return sound_file_shape(sound("missing-sound-file.wav"))

/proc/t9()
	return sound_file_shape(sound('tone.wav'))

/proc/t10()
	var/sound/S = sound(list("tone.wav", file("tone.wav"), 'tone.wav'))
	var/list/L = S.file
	return "list=[islist(L)];len=[length(L)];text=[istext(L[1])];file=[isfile(L[1])]"

/proc/t11()
	var/sound/A = sound("tone.wav")
	var/sound/B = sound(file("tone.wav"))
	return "same=[A.file == B.file];literal=[A.file == 'tone.wav']"

/proc/t12()
	var/sound/S = sound("tone-other.wav")
	return "same=[S.file == 'tone.wav']"

/proc/t13()
	var/sound/A = sound("tone-dynamic.wav")
	var/sound/B = sound("tone-dynamic.wav")
	return "same=[A.file == B.file];copy=[A.file == fcopy_rsc("tone-dynamic.wav")]"
