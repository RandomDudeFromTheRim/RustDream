/proc/t1()
	var/list/L = new(96)
	L[1] = "key"
	L[2] = "key"
	L["key"] = 1
	var/before = L.len
	L.Cut(1, 2)
	L["key"] = 2
	var/shared = L.len
	L.Cut(1, 2)
	L["key"] = 3
	var/new_key = L.len
	L[L.len] = "different"
	L["key"] = 4
	return "[before],[shared],[new_key],[L.len]|[L[L.len]]:[L["key"]]"

/proc/t2()
	var/list/L = new(96)
	L[1] = "existing"
	for(var/i in 1 to 256)
		L["k[i]"] = i
	var/list/C = L.Copy()
	C.Cut(1, 2)
	C["existing"] = 7
	return "[L.len],[C.len]|[L["k256"]],[C["k256"]],[C["existing"]]"

/proc/bench_seed()
	return 0

/proc/bench_mixed()
	var/list/L = new(256)
	for(var/i in 1 to 12000)
		L["map key [i]"] = i
	return L.len == 12256 && L["map key 12000"] == 12000 ? 100 : 0
