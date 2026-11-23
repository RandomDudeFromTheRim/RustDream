/datum/inline_fields
	var/a
	var/b

/datum/dense_fields
	var/a
	var/b
	var/c
	var/d
	var/e
	var/f

/proc/t1()
	var/datum/inline_fields/A = new
	var/datum/dense_fields/B = new
	A.a = B
	B.a = A
	B.b = B.c = B.d = B.e = B.f = 7
	var/list/L = list(A, B)
	return "a=[refcount(A) > 0];b=[refcount(B) > 0];sum=[B.b+B.c+B.d+B.e+B.f];len=[L.len]"

/proc/bench()
	var/list/held = list()
	for(var/i in 1 to 12000)
		if(i % 2)
			var/datum/inline_fields/A = new
			A.a = i
			A.b = i
			held += A
		else
			var/datum/dense_fields/B = new
			B.a = i
			B.b = B.c = B.d = B.e = B.f = i
			held += B
	var/check = 0
	for(var/i in 1 to 60)
		check += refcount(held[1]) > 0
	return check == 60 && held.len == 12000 ? 100 : 0
