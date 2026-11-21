/world
	name = "Reject Name Probe"
	tick_lag = 1

// Mirrors the loop reject_bad_name uses: index a string by a char counter,
// read text2ascii, and take length() of a single char.
/proc/t1()
	var/text = ""
	var/t_in = "Marion Bowchiew"
	text += "len=[length(t_in)]|"
	text += "c1=[t_in[1]]|"
	text += "c7=[t_in[7]]|"
	text += "ascii_c1=[text2ascii(t_in[1])]|"
	text += "ascii_c7=[text2ascii(t_in[7])]|"
	text += "len_char=[length(t_in[1])]|"

	// Walk it the way the real loop does.
	var/out = ""
	var/char = ""
	var/i = 1
	while(i <= length(t_in))
		char = t_in[i]
		if(text2ascii(char) == 32)
			out += "_"
		else
			out += char
		i += length(char)
		if(i > 40)
			break
	text += "walk=[out]|"
	text += "walk_len=[length(out)]|"
	return text

/world/New()
	var/f = "oracle_rejectname.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "REJECTNAME_DONE"
