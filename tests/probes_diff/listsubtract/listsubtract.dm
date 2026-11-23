/proc/same_lists(list/A, list/B)
	if(A.len != B.len)
		return FALSE
	for(var/i in 1 to A.len)
		if(A[i] != B[i])
			return FALSE
		if(!isnum(A[i]) && A[A[i]] != B[B[i]])
			return FALSE
	return TRUE

/proc/t1()
	var/list/L = list()
	var/list/R = list()
	for(var/i in 1 to 256)
		L += i % 17
	for(var/i in 1 to 96)
		R += i % 19
	var/list/expected = L.Copy()
	for(var/key in R)
		expected -= key
	L -= R
	return "len=[L.len];same=[same_lists(L, expected)]"

/proc/t2()
	var/list/L = list()
	var/list/R = list()
	for(var/i in 1 to 32)
		var/datum/D = new
		L.Add(D, D, D)
		L[D] = i
		R.Add(D, D)
	var/list/expected = L.Copy()
	var/list/alias = L
	for(var/key in R)
		expected -= key
	L -= R
	return "len=[L.len];same=[same_lists(L, expected)];alias=[alias == L]"

/proc/t3()
	var/list/L = list()
	for(var/i in 1 to 96)
		L += i % 8
	var/list/alias = L
	L -= alias
	return "len=[L.len];alias=[alias.len]"

/proc/t4()
	var/list/L = list()
	var/list/R = list()
	var/datum/D = new
	var/list/inner = list(1)
	for(var/i in 1 to 16)
		L.Add(null, -0.0, "key", D, /datum)
		L.Add(list(inner))
		R.Add(null, 0.0, "key", /datum)
	L["key"] = 7
	var/list/expected = L.Copy()
	for(var/key in R)
		expected -= key
	L -= R
	return "len=[L.len];same=[same_lists(L, expected)];value=[isnull(L["key"])]"

/proc/t5()
	var/list/L = list()
	var/list/R = list()
	for(var/i in 1 to 128)
		L += i
	for(var/i in 200 to 220)
		R += i
	var/list/expected = L.Copy()
	L -= R
	return "same=[same_lists(L, expected)]"

/proc/bench()
	var/list/L = list()
	var/list/R = list()
	for(var/i in 1 to 30000)
		L += i
		if(i % 2)
			R += i
	L -= R
	return L.len == 15000 ? 100 : 0
