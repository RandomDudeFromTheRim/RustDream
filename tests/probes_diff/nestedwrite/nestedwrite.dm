/world
	name = "Nested Write Probe"
	tick_lag = 1

// The exact shape of the preference save path: a list of lists, writing a
// key into the inner list obtained from the outer one.
/datum/holder
	var/list/tree = list()

/datum/holder/proc/probe_all()
	var/text = ""
	// An entry that exists, as load_preferences would have created.
	tree["character1"] = list()
	var/save_data = tree["character1"]
	text += "a_islist=[islist(save_data)]|"

	save_data["real_name"] = "Marion Bowchiew"
	text += "a_len=[length(save_data)]|"
	text += "a_read=[save_data["real_name"]]|"

	// A key that does NOT exist in the tree yet.
	var/missing = tree["character2"]
	text += "b_isnull=[isnull(missing)]|"

	// Writing through the outer list directly.
	tree["character2"] = list()
	tree["character2"]["real_name"] = "Domouhuhu Kunkit"
	text += "c_read=[tree["character2"]["real_name"]]|"
	text += "tree_json=[json_encode(tree)]|"
	return text

/proc/t1()
	var/datum/holder/h = new()
	return h.probe_all()

/world/New()
	var/f = "oracle_nestedwrite.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "NESTEDWRITE_DONE"
