// A list that contains itself, written to a savefile and read back. Its own
// probe so that a crash here does not take other savefile checks with it.

/world
	name = "savefilecycle probe"
	tick_lag = 1

/proc/flat(text)
	return replacetext(replacetext(text, "\n", "~"), "\t", ">")

/proc/fresh(name)
	fdel("tmp/[name].sav")
	return new /savefile("tmp/[name].sav")

/proc/t1()
	var/savefile/F = fresh("t1")
	var/list/L = list(1)
	L += list(L)
	var/r = "ok"
	try
		F["x"] << L
	catch (var/exception/e)
		r = "error [e.name]"
	return flat("[r]|[F.ExportText("/")]")

/proc/t2()
	var/savefile/F = new("tmp/t1.sav")
	var/list/M
	var/r = "ok"
	try
		F["x"] >> M
	catch (var/exception/e)
		r = "error [e.name]"
	if (!islist(M))
		return "[r]|notlist"
	return "[r]|[M.len]|[M[1]]|[islist(M[2])]|[M[2] == M]"

/proc/t3()
	var/savefile/F = fresh("t3")
	var/list/A = list("a")
	var/list/B = list("b", A)
	A["k"] = B
	var/r = "ok"
	try
		F["x"] << A
	catch (var/exception/e)
		r = "error [e.name]"
	return flat("[r]|[F.ExportText("/")]")

// The same list twice in one value.
/proc/t4()
	var/savefile/F = fresh("t4")
	var/list/S = list(5)
	F["x"] << list(S, S)
	var/list/M
	F["x"] >> M
	F.Flush()
	return flat("[F.ExportText("/")]|[M[1] == M[2]]|[md5(file("tmp/t4.sav"))]")

// An alist twice in one value.
/proc/t5()
	var/savefile/F = fresh("t5")
	var/alist/S = alist("a" = 1)
	F["x"] << list(S, S)
	var/list/M
	F["x"] >> M
	return flat("[F.ExportText("/")]|[M[1] == M[2]]")

// A list reference in ImportText, read back as one list.
/proc/t6()
	var/savefile/F = fresh("t6")
	var/r = F.ImportText("/", "x = list(list(5),object(\"\",6))\ny = list(1,object(\"\",0))\n")
	var/list/M
	F["x"] >> M
	var/list/Y
	F["y"] >> Y
	return flat("[r]|[F.ExportText("/")]|[M[1] == M[2]]|[Y[2] == Y]")

// A reference from an object's var back into the list that holds it.
/proc/t7()
	var/savefile/F = fresh("t7")
	var/list/S = list(5)
	var/datum/holder/H = new
	H.v = list(S)
	F["w"] << list(S, H, S)
	var/list/M
	F["w"] >> M
	var/datum/holder/H2 = M[2]
	F.Flush()
	return flat("[F.ExportText("/")]|[M[1] == M[3]]|[H2.v[1] == M[1]]|[md5(file("tmp/t7.sav"))]")

// Separate writes do not share lists.
/proc/t8()
	var/savefile/F = fresh("t8")
	var/list/S = list(5)
	F << S
	F << S
	F.cd = "/"
	var/list/P
	var/list/Q
	F >> P
	F >> Q
	return flat("[F.ExportText("/")]|[P == Q]")

/datum/holder
	var/v
