// Savefiles written by one engine read in the other: dd_made.sav was written by
// dd.exe and ours_made.sav by rustyond, both from writer/writer.dme. Each check
// opens a copy (the fixtures stay untouched) and reads it back.

/world
	name = "savefileread probe"
	tick_lag = 1

/datum/pair
	var/datum/pair/other
	var/q = 1
	var/tmp/skipped = 2
	var/list/items

/proc/helper()
	return 1

// One oracle line per check: newlines and tabs made visible.
/proc/flat(text)
	return replacetext(replacetext(text, "\n", "~"), "\t", ">")

/proc/open_copy(src_name, tag)
	var/copy = "tmp/read_[tag].sav"
	fdel(copy)
	fcopy(src_name, copy)
	return new /savefile(copy)

/proc/export_tree(fixture, tag)
	var/savefile/F = open_copy(fixture, tag)
	var/text = F.ExportText("/")
	// The 131072-character string is checked separately.
	var/at = findtext(text, "long = ")
	var/stop = findtext(text, "\n", at)
	return copytext(text, 1, at) + copytext(text, stop + 1)

/proc/scalars(fixture, tag)
	var/savefile/F = open_copy(fixture, tag)
	var/num
	var/neg
	var/big
	var/str
	var/empty
	var/nul = "unset"
	var/long
	F["num"] >> num
	F["neg"] >> neg
	F["big"] >> big
	F["str"] >> str
	F["empty"] >> empty
	F["null"] >> nul
	F["long"] >> long
	return "[num]|[neg]|[big]|[str]|[istext(empty)][length(empty)]|[isnull(nul)]|[length(long)]"

/proc/lists(fixture, tag)
	var/savefile/F = open_copy(fixture, tag)
	var/list/L
	var/list/A
	var/list/AL
	F["list"] >> L
	F["assoc"] >> A
	F["alist"] >> AL
	return "[json_encode(L)]|[json_encode(A)]|[json_encode(AL)]"

/proc/paths(fixture, tag)
	var/savefile/F = open_copy(fixture, tag)
	var/p
	var/pr
	var/matrix/M
	var/file
	var/icon/I
	F["path"] >> p
	F["proc"] >> pr
	F["matrix"] >> M
	F["file"] >> file
	F["icon"] >> I
	return "[p] [ispath(p)]|[pr]|[M.a],[M.b],[M.c],[M.d],[M.e],[M.f]|[isfile(file)] [length(file)]|[isicon(I)] [I.Width()]"

/proc/objects(fixture, tag)
	var/savefile/F = open_copy(fixture, tag)
	var/list/L
	F["pair"] >> L
	var/datum/pair/A = L[1]
	var/datum/pair/B = L[2]
	var/datum/pair/S
	F["self"] >> S
	return "[A.q] [A.skipped] [A.other == B] [B.other == A] [B.items[1] == A] [B.items[2] == B] [B.items["x"] == A]|[S.q] [S.other.other == S]"

/proc/dirs(fixture, tag)
	var/savefile/F = open_copy(fixture, tag)
	var/deep
	var/dir
	F["dir/sub/deep"] >> deep
	F["dir"] >> dir
	F.cd = "/seq"
	var/a
	var/b
	var/datum/pair/c
	F >> a
	F >> b
	F >> c
	var/eof = F.eof
	F.cd = "/imported/b"
	var/list/q
	F["c"] >> q
	F.cd = "/"
	var/list/names = F.dir
	var/odd
	F["we ird=name"] >> odd
	return "[deep]|[dir]|[a],[b],[c.q],[eof]|[json_encode(q)]|[length(names)] [("seq" in names)] [("we ird=name" in names)]|[odd]"

/proc/t1()
	return flat(export_tree("dd_made.sav", "t1"))

/proc/t2()
	return flat(export_tree("ours_made.sav", "t2"))

/proc/t3()
	return flat(scalars("dd_made.sav", "t3"))

/proc/t4()
	return flat(scalars("ours_made.sav", "t4"))

/proc/t5()
	return flat(lists("dd_made.sav", "t5"))

/proc/t6()
	return flat(lists("ours_made.sav", "t6"))

/proc/t7()
	return flat(paths("dd_made.sav", "t7"))

/proc/t8()
	return flat(paths("ours_made.sav", "t8"))

/proc/t9()
	return flat(objects("dd_made.sav", "t9"))

/proc/t10()
	return flat(objects("ours_made.sav", "t10"))

/proc/t11()
	return flat(dirs("dd_made.sav", "t11"))

/proc/t12()
	return flat(dirs("ours_made.sav", "t12"))
