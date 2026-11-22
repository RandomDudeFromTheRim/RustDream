/proc/t1()
	var/list/L = list()
	var/datum/first
	for(var/i in 1 to 512)
		var/datum/D = new
		if(!first)
			first = D
		L[D] = 0
		L[D] = i
	return "len=[L.len];first=[L[1] == first];value=[L[first]];last=[L[L[L.len]]]"

/proc/t2()
	var/datum/A = new
	var/datum/B = new
	var/list/L = list(A, A, B)
	L[B] = 0
	L[A] = 8
	var/start = L.len
	L -= A
	return "start=[start];end=[L.len];first=[L[1] == A];value=[isnull(L[A])]"

/proc/t3()
	var/datum/A = new
	var/datum/B = new
	var/list/L = list("plain", A)
	L[A] = null
	L[B] = 9
	L["plain"] = 4
	return "len=[L.len];first=[L[1]];av=[isnull(L[A])];bv=[L[B]];plain=[L["plain"]]"

/proc/t4()
	var/datum/A = new
	var/datum/B = new
	var/list/L = list()
	L[A] = 1
	var/list/alias = L
	alias[B] = 2
	L.Cut(1, 2)
	L[A] = 3
	return "len=[L.len];first=[L[1] == B];last=[L[2] == A];a=[alias[A]]"

/proc/bench()
	var/list/L = list()
	for(var/i in 1 to 30000)
		var/datum/D = new
		L[D] = 0
	return L.len == 30000 ? 100 : 0
