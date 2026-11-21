// alist and list operators, params2list, min/max, ckey, matrix ops
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "alistops probe"
	tick_lag = 1

/proc/id(x)
	return x

// "k=v" for every key of an assoc list or alist, in iteration order.
/proc/pairs(list/L)
	var/list/out = list()
	for (var/k in L)
		var/v = L[k]
		out += "[k]=[isnull(v) ? "~" : v]"
	return "[length(L)]:[jointext(out, ",")]"

/proc/try_call(list/L, what)
	try
		switch (what)
			if ("insert")
				L.Insert(2, "d")
			if ("splice")
				L.Splice(1, 2, "d")
			if ("swap")
				L.Swap(1, 2)
			if ("copy")
				L.Copy(1, 2)
			if ("cut")
				L.Cut(2, 0)
			if ("len1")
				L.len = 1
		return "ok:[pairs(L)]"
	catch(var/exception/e)
		return "ERR:[e.name]"

// alist Add, + and += keep existing values, insert missing keys
/proc/t1()
	var/alist/A = alist("a" = 1, "b" = 2)
	A.Add("b", "c")
	var/r1 = pairs(A)
	A.Add(list("x" = 5, "a" = 7, "y"))
	var/r2 = pairs(A)
	var/alist/B = A + alist("a" = 9, "z" = 3)
	var/r3 = pairs(B)
	A += list("a" = 8, "q")
	return "[r1];[r2];[r3];[pairs(A)]"

// alist |= does not overwrite
/proc/t2()
	var/alist/A = alist("a" = 1)
	A |= list("a" = 5, "b" = 6)
	A |= "c"
	return pairs(A)

// alist &= keeps only keys in the right operand
/proc/t3()
	var/alist/A = alist("a" = 1, "b" = 2, "c" = 3)
	A &= list("a", "c", "d")
	var/r1 = pairs(A)
	A &= "c"
	return "[r1];[pairs(A)]"

// alist -= itself removes only the first key; a list empties
/proc/t4()
	var/alist/A = alist("a" = 1, "b" = 2, "c" = 3)
	var/h = A
	A -= h
	var/list/L = list(1, 2, 3)
	var/g = L
	L -= g
	return "[pairs(A)];[length(L)]"

// alist Insert, Splice, Swap, Copy and Cut with a range, len
/proc/t5()
	var/list/out = list()
	for (var/what in list("insert", "splice", "swap", "copy", "cut", "len1"))
		out += try_call(alist("a" = 1, "b" = 2, "c" = 3), what)
	return jointext(out, ";")

// alist len = 0 and Find
/proc/t6()
	var/alist/A = alist("a" = 1, "b" = 2)
	var/f1 = A.Find("b")
	var/f2 = A.Find("b", 3, 4)
	var/f3 = A.Find("q")
	A.len = 0
	var/alist/B = alist("a" = 1)
	B.len = "e"
	return "[f1],[f2],[f3],[length(A)],[length(B)]"

// list & is a multiset intersection, &= too; ^= is one-for-one
/proc/t7()
	var/list/a = list(7, 1, 7, 9) & list(7, 9)
	var/list/b = list(1, 1, 1) & list(1, 1)
	var/list/c = list(1, 2, 1, 3)
	c &= list(1, 3, 3)
	var/list/d = list(7, 1, 7)
	d ^= 7
	var/list/e = list(1, 2)
	e ^= list(2, 3, 3)
	return "[jointext(a, ",")];[jointext(b, ",")];[jointext(c, ",")];[jointext(d, ",")];[jointext(e, ",")]"

// L += null and L |= null append a null
/proc/t8()
	var/list/L = list(1)
	L += null
	L |= null
	var/list/M = list(1)
	M |= null
	var/list/N = list(1) + null
	return "[length(L)],[length(M)],[length(N)]"

// alist | & ^ give alists
/proc/t9()
	var/alist/A = alist("a" = 1, "b" = 2)
	var/x = A | list("c")
	var/y = A & list("a")
	var/z = A ^ list("a", "q")
	// An alist refuses len = 1.
	return "[try_call(x, "len1")];[try_call(y, "len1")];[try_call(z, "len1")]"

// params2list bare and repeated keys
/proc/t10()
	var/list/P = params2list("x=1;y;x=2&x=3&z=&w")
	var/list/out = list()
	for (var/k in P)
		var/v = P[k]
		out += "[k]=[islist(v) ? "L([jointext(v, "/")])" : (isnull(v) ? "~" : "'[v]'")]"
	return jointext(out, ",")

/proc/try_minmax(a, b, mx)
	try
		var/r = mx ? max(a, b) : min(a, b)
		return isnull(r) ? "~" : (istext(r) ? "'[r]'" : "[r]")
	catch(var/exception/e)
		return "ERR:[e.name]"

// max and min with null and mixed types
/proc/t11()
	var/list/out = list()
	out += try_minmax(id(0), id(null), 1)
	out += try_minmax(id(null), id(0), 1)
	out += try_minmax(id(-3), id(null), 1)
	out += try_minmax(id(""), id(null), 1)
	out += try_minmax(id(null), id("s"), 1)
	out += try_minmax(id("s"), id(null), 0)
	out += try_minmax(id(null), id("s"), 0)
	out += try_minmax(id(0), id(null), 0)
	out += try_minmax(id(null), id(0), 0)
	out += try_minmax(id(5), id("a"), 1)
	out += try_minmax(id("a"), id(5), 0)
	return jointext(out, ",")

// ckey and ckeyEx keep @
/proc/t12()
	return "[ckey(id("A b@C.d"))],[ckeyEx(id("A b@C.d-e_f"))]"

// replacetext with an empty needle
/proc/t13()
	return "[replacetext(id("ABCDEF"), null, "G", 1, 2)];[replacetext(id("ABC"), "", "-")];[replacetext(id("ABCDEF"), "", "-", 3, 5)];[replacetext(id("ABCDEF"), "", "-", -2)]"

// matrix Invert rounding, MATRIX_COPY, Multiply(null), json of a matrix
/proc/t14()
	var/matrix/M = matrix(-0.6, 0, 0, 0, 2, 0)
	var/matrix/I = matrix(M)
	I.Invert()
	var/matrix/N = matrix(M, 0)
	var/matrix/K = matrix(1, 2, 3, 4, 5, 6)
	K.Multiply(null)
	return "[num2text(I.a, 9)],[N == M],[N.a],[K.f],[json_encode(K)]"

// \a and \the on text and numbers
/proc/t15()
	var/t = id("apple")
	var/n = id(5)
	var/p = id("Bob")
	return "\a [t]|\the [t]|\A [t]|\a [n]|\a [p]|\The [t]"

// regex Find/Replace loop advances through next
/proc/t16()
	var/regex/R = regex("o")
	var/text = id("foo boo")
	var/n = 0
	var/pos = 1
	while (n < 10)
		var/before = text
		text = R.Replace(text, "0", pos)
		if (text == before)
			break
		pos = R.next
		n++
	return "[text]|[n]|[R.next]"
