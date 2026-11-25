// Regression probes for the first parity-fix batch.
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "parityfix probe"
	tick_lag = 1

/proc/id(x)
	return x

/proc/inf()
	return id(1e30) * id(1e30)

/proc/nan()
	return inf() - inf()

// list.Splice clamping when item arguments are present; two-arg Splice stays Cut.
/proc/t1()
	var/list/a = list(1, 2, 3)
	a.Splice(0, 0, 9)
	var/list/b = list(1, 2, 3)
	b.Splice(5, 0, 9)
	var/list/c = list(1, 2, 3)
	c.Splice(-2, 0, 9)
	var/list/d = list(1, 2, 3)
	d.Splice(3, 1, 9)
	var/list/e = list(1, 2, 3)
	e.Splice(0, 0)
	return "[jointext(a, ",")]|[jointext(b, ",")]|[jointext(c, ",")]|[jointext(d, ",")]|[length(e)]"

// Insert with fewer than two arguments is "not enough arguments", before the alist rule.
/proc/t2()
	var/list/L = list("a", "b")
	var/out
	try
		L.Insert(2)
		out = "noerr"
	catch(var/exception/e1)
		out = e1.name
	var/alist/A = alist("a" = 1)
	var/out2
	try
		A.Insert(5)
		out2 = "noerr"
	catch(var/exception/e2)
		out2 = e2.name
	return "[out]|[out2]"

// alist Copy(0)/Cut(0) accept Start 0 as the whole alist.
/proc/t3()
	var/alist/A = alist("a" = 1, "b" = 2)
	var/alist/B = A.Copy(0)
	var/n = length(B)
	A.Cut(0)
	return "[n]|[length(A)]"

// list.Find uses ValuesEquiv on 516: null is 0, NaN bits compare.
/proc/t4()
	var/list/L = list(null, "a", 0, 5)
	return "[L.Find(0)]|[L.Find(null)]|[L.Find(nan())]"

// rand()/rand(L,H) use the 24-bit draw and FloatTos4c; rand_seed saturates.
/proc/t5()
	rand_seed(3)
	var/r1 = id(rand(0.5))
	rand_seed(3)
	var/r2 = id(rand(2.5))
	rand_seed(3)
	var/r3 = id(rand(0, 1.5))
	rand_seed(3000000000)
	var/r4 = id(rand())
	rand_seed(2147483647)
	var/r5 = id(rand())
	rand_seed(5000000000)
	var/r6 = id(rand())
	return "[r1]|[r2]|[r3]|[r4]|[r5]|[r6]"

// min/max over an alist reads keys; argument fold order is last-argument-first.
/proc/t6()
	var/alist/A = alist("b" = 1, "a" = 2)
	return "[min(A)]|[max(A)]|[isnan(min(5, nan()))]|[isnan(max(nan(), 5))]"

// num2text width cap/empty generic zero; url_encode newline/percent/full-url rules.
/proc/t7()
	var/nl = id("a\nb")
	return "[length(num2text(5, 40, 10))]|[length(num2text(5, 40, 5))]|[length(num2text(0, 0, 5))]|[url_encode(nl)]|[url_encode("%41", 1)]|[url_encode("%41")]"

// icon size caps, negative intensity, transparent non-text/empty colours.
/proc/t8()
	var/icon/I = icon('grid.png')
	I.DrawBox(rgb(255, 0, 0), 1, 1, 1, 1)
	var/p0 = I.GetPixel(1, 1)
	I.SetIntensity(-1)
	var/p1 = I.GetPixel(1, 1)
	var/out
	try
		I.Scale(5000, 10)
		out = "noerr"
	catch(var/exception/e1)
		out = e1.name
	var/out2
	try
		I.Crop(1, 1, 5000, 1)
		out2 = "noerr"
	catch(var/exception/e2)
		out2 = e2.name
	I.DrawBox(5, 2, 2, 2, 2)
	var/p2 = I.GetPixel(2, 2)
	return "[p0]|[p1]|[out]|[out2]|[isnull(p2)]"

// input()/alert() with no reachable client: bad client/default rules, alert "OK".
/proc/t9()
	var/mob/M = new()
	var/out
	try
		input(M, "m", "t")
		out = "noerr"
	catch(var/exception/e1)
		out = e1.name
	var/out2
	try
		var/x = input(M, "m", "t") as null
		out2 = isnull(x) ? "null" : "bad"
	catch(var/exception/e2)
		out2 = e2.name
	var/out3
	try
		out3 = input(M, "m", "t", "d")
	catch(var/exception/e3)
		out3 = e3.name
	var/out4
	try
		out4 = input(M, "m", "t", 5)
	catch(var/exception/e4)
		out4 = e4.name
	var/a1 = alert(M, "m", "t", "", "B")
	var/a2 = alert(M, "m")
	return "[out]|[out2]|[out3]|[out4]|[a1]|[a2]"
