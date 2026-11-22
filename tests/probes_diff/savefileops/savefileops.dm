// Savefile semantics on disk: buffers and cd/eof/dir, ExportText/ImportText,
// objects through Write()/Read(), long strings, compatibility versions, and the
// bytes of flat files (md5 of the .sav). Files go to tmp/ (gitignored).

/world
	name = "savefileops probe"
	tick_lag = 1

var/list/calls = list()

/datum/w
	var/x1 = 1
	var/tmp/t = 3
	var/global/g = 4
	var/const/c = 5
	var/list/l
	New()
		calls += "New([args.len])"
	Read(F)
		calls += "Read [F:cd]"
		..()
	Write(F)
		calls += "Write [F:cd]"
		..()

/datum/d
	var/datum/d/other
	var/datum/d/back
	var/q = 1

/datum/custom
	var/secret = 1
	Write(savefile/F)
		F["custom"] << secret * 10
	Read(savefile/F)
		F["custom"] >> secret

/obj/o
	var/v = 1
	var/list/lst = list(1)

/proc/flat(text)
	return replacetext(replacetext(text, "\n", "~"), "\t", ">")

/proc/fresh(name)
	fdel("tmp/[name].sav")
	return new /savefile("tmp/[name].sav")

// Buffers: sequential << and >>, eof, rewinding and appending.
/proc/t1()
	var/savefile/F = fresh("t1")
	var/list/out = list()
	F.cd = "seq"
	F << 1
	F << "two"
	out += "cd=[F.cd] eof=[F.eof]"
	F.cd = "/seq"
	var/a
	var/b
	var/c
	F >> a
	out += "eof1=[F.eof]"
	F >> b
	F >> c
	out += "abc=[a],[b],[isnull(c)] eof=[F.eof]"
	F.eof = 0
	F >> a
	out += "rewind=[a]"
	F.eof = 1
	F << 3
	F.cd = "/seq"
	out += "after=[F.ExportText(".")]"
	F.cd = ".."
	out += "up=[F.cd]"
	F.cd = "/a/b/c"
	F.cd = "../.."
	out += "upup=[F.cd]"
	F.cd = "/nothere/deep"
	out += "nothere=[F.cd] eof=[F.eof] dir=[json_encode(F.dir)]"
	F.cd = "/seq"
	F.eof = -1
	out += "deleted=[F.eof] [F.ExportText(".")]"
	return flat(jointext(out, "|"))

// dir: listing, Add, Remove; object directories stay hidden.
/proc/t2()
	var/savefile/F = fresh("t2")
	F["a"] << 1
	F["b"] << 2
	F["c/d"] << 3
	F["o"] << new /datum/d
	var/list/out = list()
	out += "root=[length(F.dir)] [("a" in F.dir)] [("c" in F.dir)]"
	F.cd = "/o"
	out += "objdir=[json_encode(F.dir)]"
	F.cd = "/"
	F.dir.Remove("b")
	F.dir.Add("added")
	out += "export=[F.ExportText("/")]"
	return flat(jointext(out, "|"))

// ExportText and ImportText.
/proc/t3()
	var/savefile/F = fresh("t3")
	F["n1"] << 1e7
	F["n2"] << 1/3
	F["n3"] << -0.5
	F["n4"] << 123456789
	F["n5"] << 1e-5
	F["s1"] << "q\"b\\s\nnl\ttab{x}\[y]"
	F["s2"] << "<a href='x'>&amp;</a>"
	F["we ird/na.me"] << 3
	F["a=b"] << 1
	F["a,b"] << 2
	F["dir2"] << 4
	F["dir2/child"] << 5
	F["lst"] << list(1, "a", null, list())
	F["assoc"] << list(7, "a" = 1, "b" = 2, 8, 9)
	F["al"] << alist("a" = 1, 2 = 3)
	F["path"] << /datum/d
	F["mat"] << matrix(1, 2, 3, 4, 5, 6)
	F["nul"] << null
	F["e"] << ""
	F.ImportText("/imp", "a = 1\nb = \"x\\ny\"\nc\n\td = list(1,\"q\" = 2)\ne = 1.5e+010\nf = /datum/w\ng = 1,\"two\"\n")
	return flat(F.ExportText("/") + "#" + F.ExportText("n1") + "#" + F.ExportText("dir2"))

// Objects: default Write/Read, tmp/global/const skipped, New() gets one
// argument, a reference back to the object itself.
/proc/t4()
	calls = list()
	var/savefile/F = fresh("t4")
	var/datum/w/W = new
	W.x1 = 7
	W.t = 9
	W.l = list(W)
	F["w"] << W
	var/datum/w/W2
	F["w"] >> W2
	return flat("[jointext(calls, ",")]|x1=[W2.x1] t=[W2.t] self=[W2.l[1] == W2]|[F.ExportText("/")]")

// Shared objects and cycles inside one write; separate writes don't share.
/proc/t5()
	var/savefile/F = fresh("t5")
	var/datum/d/A = new
	var/datum/d/B = new
	A.other = B
	B.back = A
	B.q = 5
	F["pair"] << list(A, B)
	var/list/L
	F["pair"] >> L
	var/datum/d/A2 = L[1]
	var/r1 = "[A2.other == L[2]] [A2.other.back == A2] [A2.q] [A2.other:q]"
	F.cd = "/s"
	F << A
	F << B
	F << A
	F.cd = "/"
	var/datum/d/X
	var/datum/d/Y
	F["pair"] >> L
	X = L[1]
	F["pair"] >> L
	Y = L[1]
	return flat("[r1]|two reads differ=[X != Y]|[F.ExportText("/")]")

// Atoms: changed built-in vars are saved, loc is not; overwriting a buffer
// drops its old object directory; a custom Write/Read pair.
/proc/t6()
	var/savefile/F = fresh("t6")
	var/obj/o/O = new
	O.name = "nm"
	O.dir = 4
	O.density = 1
	F["o"] << O
	var/obj/o/O2
	F["o"] >> O2
	var/r = "[O2.name] [O2.dir] [O2.density] [json_encode(O2.lst)] [O2.loc]"
	F["o"] << 7
	F["o/x"] << 8
	var/datum/custom/C = new
	C.secret = 4
	F["c"] << C
	var/datum/custom/C2
	F["c"] >> C2
	return flat("[r]|[C2.secret]|[F.ExportText("/")]")

// Long strings: dd.exe writes them whole and reads back the first 65535 bytes
// after the length word, stopping at a NUL; a 514-compatible file cuts them.
/proc/t7()
	var/s = "x"
	while (length(s) < 140000)
		s += s
	var/list/out = list()
	for (var/v in list(0, 514, 516))
		var/savefile/F = fresh("t7_[v]")
		F.byond_version = v
		F["long"] << s
		F["after"] << 7
		del F
		var/savefile/G = new("tmp/t7_[v].sav")
		var/r
		G["long"] >> r
		var/a
		G["after"] >> a
		out += "[v]: [G.byond_version] [isnull(r)] [length(r)] [a] [md5(file("tmp/t7_[v].sav"))]"
	return jointext(out, "|")

// The bytes of flat files match dd.exe's.
/proc/t8()
	var/savefile/F = fresh("t8")
	F.byond_version = 516
	F["num"] << 1.5
	F["str"] << "hello"
	F["nul"] << null
	F["lst"] << list(1, "a" = 2, 3)
	F["path"] << /datum/d
	F["mat"] << matrix(2, 0, 0, 0, 2, 0)
	del F
	return md5(file("tmp/t8.sav"))

// Reopening: data persists; name, cd, Lock/Unlock/Flush; a temporary file.
/proc/t9()
	var/savefile/F = fresh("t9")
	F["k"] << "v1"
	F["k"] << "v2"
	F["n/m"] << 3
	del F
	var/savefile/H = new("tmp/t9.sav")
	var/x
	H["k"] >> x
	var/y
	H["n/m"] >> y
	var/savefile/T = new
	T["a"] << 1
	var/z
	T["a"] >> z
	return "[x] [y]|[H.name]|[H.cd]|[istext(T.name)] [length(T.name) > 0] [T.cd] [z]|[H.Lock(1)] [H.Unlock()] [isnull(H.Flush())]"

// TG patterns: WRITE_FILE/READ_FILE with keys, the json_savefile importer's
// walk, icon2base64's ExportText of an icon.
/proc/t10()
	var/savefile/F = fresh("t10")
	F["scar1-1"] << "a|b;c|d;"
	F["current_scar_index"] << 2
	F["v1/v2/x"] << 1
	F["v1/y"] << "z"
	var/list/tree = list()
	var/list/dirs_to_go = list("/" = tree)
	while (length(dirs_to_go))
		var/dir = dirs_to_go[1]
		var/list/region = dirs_to_go[dir]
		dirs_to_go.Cut(1, 2)
		F.cd = dir
		for (var/entry in F.dir)
			var/entry_value
			F.cd = "[dir]/[entry]"
			if (F.eof)
				region[entry] = list()
				dirs_to_go["[dir]/[entry]"] = region[entry]
				continue
			F >> entry_value
			region[entry] = entry_value
	F.cd = "/"
	F["dummy"] << icon('blank.dmi')
	var/data = F.ExportText("dummy")
	var/list/partial = splittext(data, "{")
	var/b64 = replacetext(copytext_char(partial[2], 3, -5), "\n", "")
	// dir order follows dd.exe's string ids (docs/savefile-format.md), so
	// print the tree in a fixed order.
	var/list/v1 = tree["v1"]
	var/list/v2 = v1["v2"]
	return flat("[tree["scar1-1"]] [tree["current_scar_index"]] [v1["y"]] [v2["x"]] [length(tree)] [length(v1)]|[b64]")

// dir is live: it follows cd, and += -= and dir[i] = name edit the file.
/proc/t12()
	var/savefile/F = fresh("t12")
	F["ABC"] = 5
	F["DEF"] << 10
	var/list/out = list()
	var/list/dir = F.dir
	out += "[length(dir)] [dir == F.dir]"
	dir += "test/beep"
	out += "[length(dir)] [("test" in dir)]"
	F.cd = "test"
	out += "in test: [json_encode(dir)]"
	F.cd = "/"
	out += "back: [length(dir)]"
	dir -= "test"
	out += "removed: [length(dir)] [("test" in dir)]"
	dir[1] = "CBA"
	out += "renamed: [F["CBA"]] [isnull(F["ABC"])]"
	var/n = 0
	for (var/d in F.dir)
		F.cd = "/[d]"
		n++
	F.cd = "/"
	out += "walked [n]"
	return jointext(out, "|")

// fcopy() of a savefile writes the file out.
/proc/t11()
	var/savefile/F = fresh("t11")
	F["a"] << 1
	F["b/c"] << "x"
	fdel("tmp/t11copy.sav")
	var/ok = fcopy(F, "tmp/t11copy.sav")
	var/savefile/G = new("tmp/t11copy.sav")
	var/a
	var/c
	G["a"] >> a
	G["b/c"] >> c
	return "[ok] [a] [c]"
