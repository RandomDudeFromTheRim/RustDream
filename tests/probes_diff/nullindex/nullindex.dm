/world
	name = "Null Index Probe"
	tick_lag = 1

// `save_data?["randomise"]` reads a key from a possibly-null list. It must
// yield null rather than error.
/proc/t1()
	var/text = ""
	var/list/L = null
	var/v = L?["randomise"]
	text += "null_index_isnull=[isnull(v)]|"

	// The same where the list exists and holds nothing.
	var/list/E = list()
	text += "empty_index_isnull=[isnull(E["randomise"])]|"

	// A populated one, for contrast.
	var/list/P = list("randomise" = 1)
	text += "pop_index=[P?["randomise"]]|"

	// Chained.
	var/list/N = null
	text += "chain=[isnull(N?["a"]?["b"])]|"
	return text

/world/New()
	var/f = "oracle_nullindex.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "NULLINDEX_DONE"
