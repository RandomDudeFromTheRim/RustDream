/world
	name = "Json Shape Probe"
	tick_lag = 1

/proc/t1()
	var/text = ""
	var/empty = list()
	text += "a_empty=[json_encode(empty)]|"

	// Nested list, as a spritesheet mapping produces.
	var/nested = list()
	nested["outer"] = list("inner1", "inner2")
	text += "b_nested=[json_encode(nested)]|"

	// Assoc whose values are lists (url mappings of a group asset).
	var/group = list()
	group["a.css"] = list("x.png" = "asset.1.png")
	text += "c_group=[json_encode(group)]|"

	// Many entries, as a big spritesheet has.
	var/many = list()
	for (var/i = 1 to 50)
		many["state[i].png"] = "asset.[i].png"
	text += "d_many_len=[length(json_encode(many))]|"

	// A list holding a null value.
	var/withnull = list()
	withnull["k"] = null
	text += "e_null=[json_encode(withnull)]|"

	// A plain array (no assoc), as a fallback transport returns.
	var/arr = list("one", "two")
	text += "f_arr=[json_encode(arr)]|"

	// url_encode over each, to see which produce empty.
	text += "g_url_empty=[url_encode(json_encode(empty))]|"
	text += "h_url_nested=[url_encode(json_encode(nested))]|"
	text += "i_url_arr=[url_encode(json_encode(arr))]|"
	return text

/world/New()
	var/f = "oracle_jsonshape.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "JSONSHAPE_DONE"
