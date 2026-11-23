/proc/t1()
	var/list/L = list()
	for(var/i in 1 to 128)
		L["k[i]"] = i
	var/list/alias = L
	var/removed = values_cut_over(L, 96)
	return "len=[L.len];removed=[removed];first=[L[1]];last=[L[L.len]];alias=[alias == L]"

/proc/t2()
	var/list/L = list()
	for(var/i in 1 to 96)
		L["k[i]"] = i
	L.Add("keep", "keep", "remove")
	L["keep"] = 7
	L["remove"] = 120
	values_cut_over(L, 110)
	return "len=[L.len];keep=[L["keep"]];removed=[isnull(L["remove"])]"

/proc/t3()
	var/list/L = list()
	for(var/i in 1 to 128)
		L["k[i]"] = i
	var/removed = values_cut_under(L, 200)
	return "len=[L.len];removed=[removed]"

/proc/bench()
	var/list/L = list()
	for(var/i in 1 to 30000)
		L["k[i]"] = i
	values_cut_over(L, 15000)
	return L.len == 15000 && L["k15000"] == 15000 ? 100 : 0
