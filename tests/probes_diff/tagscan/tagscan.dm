/datum/tagged/New()
	tag = "class_tag"

/proc/t1()
	var/list/keep = list()
	for(var/i in 1 to 1000)
		keep += new /datum
	var/datum/tagged/D = new
	var/before = locate("class_tag") == D
	D.tag = "renamed_tag"
	var/after = isnull(locate("class_tag")) && locate("renamed_tag") == D
	D.vars["tag"] = "proxy_tag"
	var/proxy = isnull(locate("renamed_tag")) && locate("proxy_tag") == D
	del D
	return "before=[before];after=[after];proxy=[proxy];gone=[isnull(locate("proxy_tag"))]"

// Explicit performance workload; the oracle harness does not call it.
/proc/bench()
	var/list/keep = list()
	for(var/i in 1 to 100000)
		keep += new /datum
	var/datum/target = new
	target.tag = "benchmark_target"
	var/found = 0
	for(var/i in 1 to 100)
		found += locate("benchmark_target") == target
	return found
