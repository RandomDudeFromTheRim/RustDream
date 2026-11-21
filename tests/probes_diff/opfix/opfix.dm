// opcode audit quick fixes: PushEval, IsIn, aug ops, ispath, text2path, iterators, overloads
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "opfix probe"
	tick_lag = 1

/datum/pe
	var/n = 1

/datum/ov
	var/v = 0
	var/log = ""

/datum/ov/New(x)
	v = x

/datum/ov/proc/operator-(b)
	if (isnull(b))
		return new /datum/ov(-v)
	return new /datum/ov(v - b)

/datum/ov/proc/operator++(post)
	log += "inc[isnull(post) ? "" : post];"
	v++

/datum/ov/proc/operator--(post)
	log += "dec[isnull(post) ? "" : post];"
	v--
	return new /datum/ov(v)

/datum/ov/proc/operator**(b)
	return "pow[b]"

/datum/ov/proc/operator<=>(b)
	return 7

/datum/plain

/obj/a
/obj/a/b
/mob/b

/proc/helper(x)
	return "helper[x]"

/proc/csa(a, b)
	if (a)
		return "[a]-[b]"
	return .(arglist(list(4, 5)))

/proc/err(code)
	return code

// PushEval: a compound assignment read as a value.
/proc/t1()
	var/x = 1
	var/y = max(x += 5, 0)
	return "[x],[y]"

/proc/t2()
	var/datum/pe/d = new
	var/y = max(d.n *= 3, 0)
	return "[d.n],[y]"

/proc/t3()
	var/list/L = list(2, 3)
	var/y = max(L[2] -= 1, 0)
	return "[L[2]],[y],[L.len]"

// `in` on atom containers and world.
/proc/t4()
	var/obj/a = new
	var/obj/b = new(a)
	var/mob/m = new
	var/obj/c = new(m)
	return "[b in a],[a in b],[c in m],[b in m],[b in world],[m in world]"

/proc/t5()
	var/datum/d = new
	var/obj/o = new
	return "[d in world],[d in o],[5 in o],[null in o]"

// statpanel() with no client.
/proc/t6()
	var/a = 5
	try
		statpanel("p", "n", "v")
	catch (var/exception/e)
		return "caught:[e.name],[a]"
	return "none"

/proc/t7()
	try
		var/r = statpanel("x")
		return "none:[r]"
	catch (var/exception/e)
		return "caught:[e.name]"

// /= and ^=
/proc/t8()
	var/x = 4
	try
		x /= 0
	catch (var/exception/e)
		return "caught:[e.name],[x]"
	return "none:[x]"

/proc/t9()
	var/x = 4
	try
		x /= "a"
	catch (var/exception/e)
		return "caught:[e.name],[x]"
	return "none:[x]"

/proc/t10()
	var/x = null
	var/y = 6
	x /= 2
	try
		y /= null
	catch (var/exception/e)
		return "caught:[e.name],[isnull(x)],[x],[y]"
	return "none:[isnull(x)],[x],[y]"

/proc/t11()
	var/list/L = list(1, 2)
	var/list/M = L
	L ^= list(2, 3)
	return "[M == L],[jointext(L, ",")],[jointext(M, ",")]"

// ** errors
/proc/t12()
	var/b = -2
	try
		var/r = b ** 0.5
		return "none:[r]"
	catch (var/exception/e)
		return "caught:[e.name]"

/proc/t13()
	var/b = -2
	var/e = 2
	var/n = -8
	var/third = 1 / 3
	var/out = "[b ** e],[b ** 3]"
	try
		out += ",[n ** third]"
	catch (var/exception/x)
		out += ",caught:[x.name]"
	return out

// ispath(x)
/proc/t14()
	return "[ispath(/sound)],[ispath(/image)],[ispath(/vector)],[ispath(/list)],[ispath(/proc/t1)],[ispath(/obj)],[ispath(/datum)],[ispath(/matrix)],[ispath(/mutable_appearance)]"

/proc/t15()
	var/x = /icon
	var/y = /client
	var/z = /savefile
	var/w = /regex
	return "[ispath(x)],[ispath(y)],[ispath(z)],[ispath(w)],[ispath(5)],[ispath("/obj")],[ispath(null)]"

// text2path
/proc/t16()
	var/a = text2path(5)
	var/b = text2path(null)
	var/c = text2path("/proc/t1")
	var/d = text2path("/obj/a/b")
	var/e = text2path("/datum/ov/proc/operator**")
	return "[isnull(a)],[isnull(b)],[c],[ispath(c)],[d],[ispath(d, /obj/a)],[e]"

/proc/t17()
	var/c = text2path("/proc/helper")
	return "[c == /proc/helper],[call(c)(3)]"

// for (k, v in X) on non-lists
/proc/t18()
	var/obj/a = new
	var/obj/b = new(a)
	b.name = "bee"
	var/out = ""
	for (var/k, v in a)
		out += "[k]=[isnull(v) ? "null" : v];"
	return out

/proc/t19()
	var/out = ""
	for (var/k, v in list(1, "x" = 2))
		out += "[k]=[isnull(v) ? "null" : v];"
	return out

// typesof keeps each result's own tag
/proc/t20()
	var/list/L = typesof(/obj/a, /mob/b)
	return "[L.len],[L[3] == /mob/b],[ispath(L[3], /mob)],[ispath(L[3], /obj)],[L[3]]"

// astype
/proc/t21()
	var/list/L = list(1)
	var/obj/o = new
	var/datum/d = new
	return "[astype(L, /list) == L],[isnull(astype(5, /list))],[astype(o, /obj) == o],[isnull(astype(d, /obj))],[isnull(astype("x", /list))]"

// <=>
/proc/t22()
	var/a = 1
	var/b = 2
	var/n = null
	var/s = "a"
	var/t = "b"
	return "[a <=> b],[b <=> a],[a <=> a],[n <=> a],[a <=> n],[s <=> t],[t <=> s],[s <=> s]"

/proc/t23()
	var/a = 1
	var/s = "a"
	try
		return "none:[a <=> s]"
	catch (var/exception/e)
		return "caught:[e.name]"

/proc/t24()
	var/datum/ov/o = new(3)
	return "[o <=> 1]"

// .(arglist(L))
/proc/t25()
	return csa(0, 0)

// call() with text paths
/proc/t26()
	var/out = "[call("/proc/helper")(1)]"
	try
		out += ",[call("helper")(2)]"
	catch (var/exception/e)
		out += ",caught:[e.name]"
	try
		out += ",[call("/obj/a")(2)]"
	catch (var/exception/e2)
		out += ",caught:[e2.name]"
	out += ",[call("/proc/helper")(arglist(list(4)))]"
	return out

// Unary minus, ++/-- overloads
/proc/t27()
	var/datum/ov/o = new(3)
	var/datum/ov/n = -o
	return "[n.v],[o.v]"

/proc/t28()
	var/datum/ov/o = new(3)
	var/datum/ov/keep = o
	o++
	++o
	var/r1 = o++
	var/r2 = ++o
	return "[o == keep],[o.v],[o.log],[r1 == keep],[r2 == keep],[isnull(r1)],[isnull(r2)]"

/proc/t29()
	var/datum/ov/o = new(3)
	var/datum/ov/keep = o
	o--
	var/a = (o == keep)
	--o
	var/b = (o == keep)
	var/datum/ov/r1 = o--
	var/datum/ov/r2 = --o
	return "[a],[b],[o.v],[keep.log],[r1 == keep],[istype(r1)],[istype(r2)]"

/proc/t30()
	var/datum/plain/p = new
	try
		p++
		return "none:[p]"
	catch (var/exception/e)
		return "caught:[e.name]"

/proc/t31()
	var/datum/plain/p = new
	try
		var/q = -p
		return "none:[q]"
	catch (var/exception/e)
		return "caught:[e.name]"

// ** overloads, including x**2 and x**-1
/proc/t32()
	var/datum/ov/o = new(3)
	return "[o ** 2],[o ** -1],[o ** 3]"

// round/ceil/trunc/fract and unary minus on vectors
/proc/t33()
	var/vector/v = vector(1.5, -2.5, 3.25)
	var/vector/r = round(v)
	var/vector/c = ceil(v)
	var/vector/t = trunc(v)
	var/vector/f = fract(v)
	var/vector/n = -v
	return "[r.x],[r.y],[r.z];[c.x],[c.y],[c.z];[t.x],[t.y],[t.z];[f.x],[f.y],[f.z];[n.x],[n.y],[n.z]"

/proc/t34()
	var/vector/v = vector(2, -3)
	try
		var/vector/s = v ** 2
		return "none:[istype(s, /vector)],[s]"
	catch (var/exception/e)
		return "caught:[e.name]"

// ||= on a list element whose right side indexes another list (PushCacheKey)
/proc/t35()
	var/list/L = list("a" = null, "b" = 1)
	var/list/M = list("x" = "y")
	L["a"] ||= M["x"]
	L["b"] ||= M["x"]
	return "[L["a"]],[L["b"]]"

// for (i in a to b) with a non-number bound
/proc/t36()
	var/n = null
	var/out = ""
	try
		for (var/i in 1 to n)
			out += "[i];"
	catch (var/exception/e)
		return "caught:[e.name]"
	return "ok:[out]"

/proc/t37()
	var/n = "3"
	var/out = ""
	try
		for (var/i in 1 to n)
			out += "[i];"
	catch (var/exception/e)
		return "caught:[e.name]"
	return "ok:[out]"

/proc/t38()
	var/s = 2
	var/n = 5
	var/out = ""
	try
		for (var/i in 1 to n step s)
			out += "[i];"
	catch (var/exception/e)
		return "caught:[e.name]"
	return "ok:[out]"

/proc/t39()
	var/s = "a"
	var/n = 5
	var/out = ""
	try
		for (var/i in 1 to n step s)
			out += "[i];"
	catch (var/exception/e)
		return "caught:[e.name]"
	return "ok:[out]"

// link/ftp/run with no client: no error
/proc/t40()
	usr << link("http://example.invalid")
	world << link("http://example.invalid")
	usr << ftp("opfix.dm", "x.txt")
	usr << run("opfix.dm")
	return "ok"

// round(x) on non-numbers
/proc/t41()
	var/n = null
	return "[round(n)],[ceil(n)],[trunc(n)],[fract(n)]"

/proc/t42()
	var/datum/plain/p = new
	try
		var/q = round(p)
		return "none:[q]"
	catch (var/exception/e)
		return "caught:[e.name]"

/proc/t43()
	var/datum/plain/p = new
	try
		var/q = p ** 2
		return "none:[q]"
	catch (var/exception/e)
		return "caught:[e.name]"

// --x as a value: is the returned datum stored?
/proc/t44()
	var/datum/ov/o = new(3)
	var/datum/ov/keep = o
	var/r = --o
	return "[o == keep],[o == r],[r == keep]"

/proc/t45()
	var/datum/ov/o = new(3)
	var/datum/ov/keep = o
	var/r = o--
	return "[o == keep],[o == r],[r == keep]"

// statpanel() with a usr that has no client
/proc/t46()
	usr = new /mob
	var/a = 5
	statpanel("p", "n", "v")
	return "[a],[statpanel("x") ? 1 : 0]"

// a long loop with loop_checks on (the default)
/proc/t47()
	var/n = 0
	for (var/i in 1 to 200000)
		n++
	return n

/proc/t48()
	var/n = 0
	while (n < 200000)
		n++
	return n

// vectors: * and / by vectors, compound assignment
/proc/t49()
	var/vector/A = vector(3, 3)
	var/vector/B = vector(4, 4, 4)
	var/vector/C = A * B
	var/vector/D = vector(0, 8) / vector(2, 4)
	return "[C.x],[C.y],[C.z];[D.x],[D.y]"

/proc/t50()
	var/vector/A = vector(3, 3)
	var/vector/keep = A
	A += vector(4, 4, 4)
	var/vector/B = vector(1, 2)
	B *= 3
	var/vector/E = vector(6, 8)
	E /= 2
	var/vector/F = vector(6, 8)
	F -= vector(1, 1)
	return "[A.x],[A.y],[A.z];[keep.x],[keep.z];[B.x],[B.y];[E.x],[E.y];[F.x],[F.y]"

/proc/t51()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/N = matrix(7, 8, 9, 10, 11, 12)
	M += N
	var/matrix/P = matrix(1, 0, 0, 0, 1, 0)
	P *= 2
	return "[M.a],[M.b],[M.c],[M.d],[M.e],[M.f];[P.a],[P.b],[P.c],[P.d],[P.e],[P.f]"

// comparisons with a proc path, icon or file
/proc/t52()
	var/d = 3
	var/p = /proc/helper
	var/i = icon()
	var/fl = file("x.tmp")
	var/out = "[d < p],[d >= p],[d < i],[d > fl]"
	try
		out += ",[p < 1]"
	catch (var/exception/e)
		out += ",caught:[e.name]"
	return out

// bad arg name, path-keyed arguments
/proc/argtest(a, b, c)
	return "[a]|[b]|[c]"

/proc/t53()
	try
		return argtest(z = 1)
	catch (var/exception/e)
		return "caught:[e.name]"

/proc/t54()
	return argtest(/obj = 2, 6)

/proc/t55()
	try
		return argtest(arglist(list("q" = 1)))
	catch (var/exception/e)
		return "caught:[e.name]"

// :=
/datum/ai
	var/v = 0

/datum/ai/proc/operator:=(b)
	v = b * 2

/proc/t56()
	var/a = 5
	a := 10
	var/datum/ai/c = new
	var/datum/ai/keep = c
	c := 7
	return "[a],[c == keep],[c.v]"

// new /list with dimensions; negative EmptyList
/proc/t57()
	var/list/a = new /list(2, 3)
	var/list/b = new /list(2, -1)
	var/list/c = new /list(1.5, 2.5)
	var/list/d = new /list(-1, 2)
	return "[a.len],[length(a[1])],[islist(a[1])];[b.len],[length(b[1])];[c.len],[length(c[1])];[d.len]"

/proc/mk1(n)
	var/list/L[n]
	return L

/proc/t58()
	var/a = mk1(-1)
	var/b = mk1(-0.5)
	var/c = mk1(-2)
	var/d = mk1(1.5)
	return "[isnull(a)],[islist(b)],[length(b)],[isnull(c)],[length(d)]"

// istype with /alist
/proc/t59()
	var/alist/AL = alist("a" = 1)
	var/list/L = list()
	var/vector/V = vector(1, 2)
	return "[istype(AL, /alist)],[istype(AL, /list)],[istype(L, /alist)],[istype(L, /list)],[istype(V, /vector)],[istype(V, /alist)],[islist(AL)]"

// writing a text index
/proc/t60()
	var/value = "abc"
	try
		value[1] = "x"
	catch (var/exception/e)
		return "caught:[e.name]"
	return "none:[value]"

/proc/t61()
	var/value = "abc"
	try
		value["1"] = "x"
	catch (var/exception/e)
		return "caught:[e.name]"
	return "none:[value]"

// initial() on non-fields
/datum/iv
	var/A = 5
	var/list/L = list(1, 2, 3)

var/global/gvar = 4

/proc/t62(x = 3)
	var/datum/iv/o = new
	o.A = 2
	o.L[2] = 9
	gvar = 8
	x = 6
	var/loc = 1
	loc = 2
	return "[initial(o.vars["A"])],[initial(o.L[2])],[initial(gvar)],[initial(x)],[initial(loc)]"

// typesof follows inheritance and skips non-types
/proc/t63()
	var/list/a = typesof(null)
	var/list/b = typesof(5)
	var/list/c = typesof(/datum)
	var/list/d = typesof(/obj/a, null)
	return "[a.len],[b.len],[(/obj/a/b in c)],[(/mob/b in c)],[d.len]"

// recursion limit
var/global/maxdepth = 0
/proc/recurse(n)
	maxdepth = n
	recurse(n + 1)

/proc/t64()
	maxdepth = 0
	try
		recurse(1)
	catch (var/exception/e)
		var/nl = findtext(e.name, "\n")
		return "caught:[copytext(e.name, 1, nl)]|[copytext(e.name, nl + 1)]"
	return "none"

/proc/t65()
	maxdepth = 0
	try
		recurse(1)
	catch
	// dd.exe reaches 199 here; rustyond runs tN without /world/New and call() above it.
	return maxdepth >= 199 && maxdepth <= 201


// PushEval after ||= and &&=
/proc/t66()
	var/x = null
	var/y = (x ||= 5)
	var/z = 3
	var/w = (z &&= 0)
	return "[x],[y],[z],[w]"

/proc/t67()
	var/list/L = list("a" = 1)
	var/y = max(L["a"] += 4, 0)
	var/datum/pe/d = new
	var/q = (d.n ||= 7)
	return "[L["a"]],[y],[q]"

// x ** 2 and x ** -1 on text and lists
/proc/t68()
	var/t = "abc"
	try
		var/q = t ** -1
		return "none:[q]"
	catch (var/exception/e)
		return "caught:[e.name]"

// vector + vector makes a new vector
/proc/t69()
	var/vector/A = vector(3, 3)
	var/vector/B = vector(4, 4, 4)
	var/vector/R = A + B
	return "[R.x],[R.y],[R.z];[A.x],[A.y],[A.z];[R == A]"

// json_decode with flags
/proc/t70()
	var/list/a = json_decode("\[1,2]", 0)
	var/list/b = json_decode("{\"k\":3}", 1)
	return "[a.len],[a[2]],[b["k"]]"
