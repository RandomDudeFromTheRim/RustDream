// text2file/file2text newline translation on Windows dd.exe, measured through
// length(file(...)) (bytes on disk) and the text read back.
var/global/CR = ascii2text(13)

/proc/esc(t)
	t = replacetext(t, CR, "<CR>")
	t = replacetext(t, "\n", "<LF>")
	return t

/proc/roundtrip(name, txt)
	fdel(name)
	text2file(txt, name)
	var/back = file2text(name)
	return "disk=[length(file(name))]|back=[esc(back)]|blen=[length(back)]"

/proc/t1()
	return roundtrip("nl_a.txt", "abc")

/proc/t2()
	return roundtrip("nl_b.txt", "hello\n")

/proc/t3()
	return roundtrip("nl_c.txt", "a[CR]\nb")

/proc/t4()
	return roundtrip("nl_d.txt", "a[CR]b")

/proc/t5()
	fdel("nl_e.txt")
	text2file("one", "nl_e.txt")
	text2file("two\n", "nl_e.txt")
	var/back = file2text("nl_e.txt")
	return "disk=[length(file("nl_e.txt"))]|back=[esc(back)]"

/proc/t6()
	// A file with bare LF line endings, written byte-exact by fcopy from a cache file.
	fdel("nl_f.txt")
	fcopy("lf_only.txt", "nl_f.txt")
	var/back = file2text("nl_f.txt")
	return "disk=[length(file("nl_f.txt"))]|back=[esc(back)]|blen=[length(back)]"

/proc/t7()
	return roundtrip("nl_g.txt", "")

/proc/t8()
	return roundtrip("nl_h.txt", "x\n\ny[CR][CR]\n")

/proc/t9()
	var/back = file2text("crlf_mixed.txt")
	return "disk=[length(file("crlf_mixed.txt"))]|back=[esc(back)]|blen=[length(back)]"

/proc/t10()
	fdel("nl_i.txt")
	var/f = file("nl_i.txt")
	f << "line"
	var/back = file2text("nl_i.txt")
	return "disk=[length(file("nl_i.txt"))]|back=[esc(back)]"

/proc/t11()
	fdel("nl_j.txt")
	var/f = file("nl_j.txt")
	f << "a\nb"
	f << "c[CR]"
	var/back = file2text(f)
	return "disk=[length(f)]|back=[esc(back)]"

/proc/t12()
	// file2text on a file() value with mixed endings reads the same way as a path.
	var/back = file2text(file("crlf_mixed.txt"))
	return "back=[esc(back)]"

/world/New()
	var/out = "T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\nT11=[t11()]\nT12=[t12()]\n"
	text2file(out, "oracle_textfilenl.txt")
