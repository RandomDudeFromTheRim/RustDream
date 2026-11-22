// findtext bounds, nonspantext, _char forms, splittext
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Arguments go through id() so dm.exe cannot fold the calls at compile time.

/world
	name = "textpos probe"
	tick_lag = 1

/proc/id(x)
	return x

// Renders a list with each item's shape: null as ~, text quoted.
/proc/show(list/L)
	if (!islist(L))
		return "notlist:[L]"
	var/list/out = list()
	for (var/x in L)
		if (isnull(x))
			out += "~"
		else if (istext(x))
			out += "'[x]'"
		else
			out += "[x]"
	return "[length(L)]:[jointext(out, "|")]"

// findtext with negative Start
/proc/t1()
	return "[findtext(id("Banana"), "na", -3)],[findtext(id("Banana"), "na", -2)],[findtext(id("Banana"), "na", -100)],[findtext(id("Banana"), "na", 100)],[findtext(id("Banana"), "a", 0)],[findtext(id("Banana"), "na", -6)]"

// findtext with negative End
/proc/t2()
	return "[findtext(id("Banana"), "na", 1, -1)],[findtext(id("Banana"), "na", 1, -2)],[findtext(id("Banana"), "na", 2, -3)],[findtext(id("Banana"), "an", -4, -1)],[findtextEx(id("BaNana"), "Na", -4)],[findtextEx(id("Banana"), "na", 1, -4)]"

// findlasttext bounds
/proc/t3()
	return "[findlasttext(id("Banana"), "na")],[findlasttext(id("Banana"), "na", -3)],[findlasttext(id("Banana"), "na", 4)],[findlasttext(id("Banana"), "na", 0)],[findlasttext(id("Banana"), "na", -1)],[findlasttext(id("Banana"), "a", 0, 3)],[findlasttext(id("Banana"), "a", 0, -3)],[findlasttextEx(id("BaNaNa"), "Na", -2)]"

// findtext_char with negative bounds over multibyte text
/proc/t4()
	var/e = ascii2text(233)
	var/s = "[e]b[e]b[e]b"
	return "[findtext_char(s, "b", -3)],[findtext_char(s, "b", 1, -1)],[findlasttext_char(s, "b", -2)],[findtext(s, "b", -3)]"

// nonspantext
/proc/t5()
	return "[nonspantext(id("apples, oranges"), ", ")],[nonspantext(id("abc"), "c", 2)],[nonspantext(id("abc"), "x", -2)],[nonspantext(id("abc"), "a")],[nonspantext(id(""), "a")],[nonspantext(id("abcabc"), "c", 4)],[nonspantext(id("abc"), "")]"

// nonspantext_char over multibyte text
/proc/t6()
	var/e = ascii2text(233)
	var/s = "[e][e]xa"
	return "[nonspantext_char(s, "x")],[nonspantext_char(s, "a", 2)],[nonspantext_char(s, "q", -2)],[nonspantext(s, "x")]"

// text2ascii_char
/proc/t7()
	var/e = ascii2text(233)
	var/s = "[e]b"
	return "[text2ascii_char(s, 1)],[text2ascii_char(s, 2)],[text2ascii_char(s, -1)],[text2ascii_char(id("abc"), 3)],[text2ascii(s, 2)],[text2ascii_char(id("abc"), 5)]"

// length_char of non-text
/proc/t8()
	var/e = ascii2text(233)
	return "[length_char(list(1, 2, 3))],[length_char(id(5))],[length_char(id(null))],[length_char("ab[e]")],[length("ab[e]")]"

// copytext_char of non-text
/proc/t9()
	var/a = copytext_char(id(123), 1, 2)
	var/b = copytext_char(id(null), 1, 2)
	return "[isnull(a)]:'[a]',[isnull(b)]:'[b]'"

// splittext Start/End are text positions
/proc/t10()
	return "[show(splittext(id("a,b,c"), ",", 3))];[show(splittext(id("a,b,c"), ",", 1, 4))];[show(splittext(id("a,b,c"), ",", -3))];[show(splittext(id("a,b,c"), ",", 1, -2))];[show(splittext(id("a,b,c"), ",", 2, 3))]"

// splittext include_delimiters
/proc/t11()
	return "[show(splittext(id("a,b"), ",", 1, 0, TRUE))];[show(splittext(id("a::b::c"), "::", 1, 0, 1))];[show(splittext(id(",a,"), ",", 1, 0, 1))]"

// splittext with a regex delimiter
/proc/t12()
	return "[show(splittext(id("a1b2c"), regex("\\d")))];[show(splittext(id("a1b2c"), regex("(\\d)")))];[show(splittext(id("a1b2c"), regex("(\\d)|(x)")))];[show(splittext(id("a1b2c"), regex("(\\d)"), 1, 0, TRUE))];[show(splittext(id("aXbxc"), regex("x", "i")))]"

// splittext edge cases
/proc/t13()
	return "[show(splittext(id(""), ","))];[show(splittext(id("abc"), ""))];[show(splittext(id("a,,b"), ","))];[show(splittext(id("abc"), ","))];[show(splittext(id("a,b,"), ","))]"

// splittext_char positions over multibyte text
/proc/t14()
	var/e = ascii2text(233)
	var/s = "[e],[e],[e]"
	var/list/a = splittext_char(s, ",", 3)
	var/list/b = splittext(s, ",", 3)
	var/list/c = splittext_char(s, ",", 1, 0, TRUE)
	return "[length(a)]:[length(a[1])],[length(b)]:[length(b[1])],[length(c)]"

// splittext with a regex and Start/End
/proc/t15()
	return "[show(splittext(id("a1b2c3d"), regex("\\d"), 3))];[show(splittext(id("a1b2c3d"), regex("\\d"), 1, 4))];[show(splittext(id("a12b"), regex("\\d*")))]"

// text2ascii_char out of range on ASCII and multibyte text
/proc/t16()
	var/e = ascii2text(233)
	return "[text2ascii_char("[e]bc", 99)],[text2ascii_char("[e]bc", 0)],[text2ascii_char(id("abc"), 0)],[text2ascii_char("[e]bc", -9)],[text2ascii_char(id("abc"), -9)],[text2ascii_char("[e]bc", 4)],[text2ascii_char(id(5), 1)]"
