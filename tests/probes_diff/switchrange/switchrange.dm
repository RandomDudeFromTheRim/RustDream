/world
	name = "Switch Range Probe"
	tick_lag = 1

// reject_bad_name dispatches on text2ascii(char) with range cases such as
// `if(65 to 90)`. If range matching is broken every character falls through
// to default, the output stays empty, and the name is rejected.
/proc/t1()
	var/text = ""
	var/out = ""
	var/t_in = "Marion Bowchiew"
	var/t_len = length(t_in)
	var/char = ""
	var/i = 1
	while(i <= t_len)
		char = t_in[i]
		switch(text2ascii(char))
			if(65 to 90)
				out += "U"
			if(97 to 122)
				out += "l"
			if(48 to 57)
				out += "n"
			if(32)
				out += "_"
			else
				out += "."
		i += length(char)
	text += "classes=[out]|"

	// A single-value switch, for contrast.
	var/s = ""
	switch(7)
		if(1 to 5)
			s = "low"
		if(6 to 10)
			s = "high"
		else
			s = "none"
	text += "seven=[s]|"
	return text

/world/New()
	var/f = "oracle_switchrange.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "SWITCHRANGE_DONE"
