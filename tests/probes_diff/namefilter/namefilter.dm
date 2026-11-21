/world
	name = "Name Filter Probe"
	tick_lag = 1

// Mirrors /proc/filter_name_ic: cmptext against each bad name, then the
// regex IC filters (which are empty when no word_filter.toml is loaded).
/proc/t1()
	var/text = ""
	var/name = "Marion Bowchiew"

	// 1. cmptext: case-insensitive compare.
	text += "cmp_eq=[cmptext("space", "space")]|"
	text += "cmp_ne=[cmptext(name, "space")]|"
	text += "cmp_case=[cmptext("SPACE", "space")]|"

	// 2. The real loop, verbatim.
	var/hit = FALSE
	for(var/bad_name in list("space", "floor", "wall", "r-wall", "monkey", "unknown", "inactive ai"))
		if(cmptext(name, bad_name))
			hit = TRUE
			break
	text += "loop_hit=[hit]|"

	// 3. A null regex, as an unconfigured filter holds, matched against text.
	var/regex/R = null
	text += "null_regex_find=[R?.Find(name)]|"

	// 4. copytext_char, which strips a trailing space.
	text += "cut=[copytext_char("abc ", 1, -1)]|"
	return text

/world/New()
	var/f = "oracle_namefilter.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "NAMEFILTER_DONE"
