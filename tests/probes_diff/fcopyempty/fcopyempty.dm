/world
	name = "fcopy empty destination Probe"
	tick_lag = 1

// Mirrors TG's md5asfile() without rust_g: copy to a scratch path, hash the
// scratch file, then delete it. The source is deliberately absent.
/proc/md5asfile(source)
	var/filename = "tmp/fcopyempty.md5"
	fcopy(source, filename)
	. = md5(file(filename))
	fdel(filename)

/proc/t1()
	var/text = ""
	var/missing = file("does/not/exist/fcopyempty.bin")
	var/dst = "tmp/fcopyempty.scratch"
	fdel(dst)
	text += "dst_before=[fexists(dst)]|"
	text += "src_exists=[fexists(missing)]|"
	text += "src_isfile=[isfile(missing)]|"

	var/copied = fcopy(missing, dst)
	text += "fcopy=[copied]|"
	text += "dst_after=[fexists(dst)]|"
	text += "dst_len=[length(file(dst))]|"
	text += "dst_md5=[md5(file(dst))]|"
	text += "md5asfile=[md5asfile(missing)]|"

	var/rsc = fcopy_rsc(missing)
	text += "fcopy_rsc_null=[isnull(rsc)]|"
	text += "fcopy_rsc_isfile=[isfile(rsc)]|"

	// A successful copy still copies the bytes normally.
	var/source_path = "fcopyempty_source.txt"
	var/dst2 = "tmp/fcopyempty_copy.txt"
	text2file("hello fcopy\n", source_path)
	fdel(dst2)
	text += "src_copy=[fcopy(file(source_path), dst2)]|"
	text += "copy_same=[file2text(dst2) == file2text(source_path)]|"
	text += "copy_md5=[md5(file(dst2))]|"

	fdel(source_path)
	fdel(dst)
	fdel(dst2)
	return text

/world/New()
	text2file("T1=[t1()]\n", "oracle_fcopyempty.txt")
	world.log << "FCOPYEMPTY_DONE"
