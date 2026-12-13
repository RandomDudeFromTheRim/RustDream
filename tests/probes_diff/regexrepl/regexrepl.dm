// regex Replace specials, proc replacement, text/flags vars
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "regexrepl probe"
	tick_lag = 1

/proc/id(x)
	return x

/proc/swap_word(match, first, rest)
	return "[rest][first]"

/proc/upper_match(match)
	return uppertext(match)

/proc/count_args(...)
	return "<[length(args)]:[jointext(args, "/")]>"

/proc/give_null(match)
	return null

/proc/give_num(match)
	return 42

// $& $` $' and $0 $$ in a replacement
/proc/t1()
	var/regex/R = regex("b")
	var/a = R.Replace(id("abc"), "<$&>")
	R = regex("b")
	var/b = R.Replace(id("abc"), "<$`>")
	R = regex("b")
	var/c = R.Replace(id("abc"), "<$'>")
	R = regex("b")
	var/d = R.Replace(id("abc"), "<$0|$$|$1>")
	return "[a];[b];[c];[d]"

// global Replace with $` and $'
/proc/t2()
	var/regex/R = regex("b", "g")
	return R.Replace(id("abcbd"), "($`|$')")

// a proc as the replacement
/proc/t3()
	var/regex/R = regex("(\\w)(\\w*)", "g")
	var/a = R.Replace(id("hello big world"), /proc/swap_word)
	var/b = replacetext(id("abcb"), regex("b", "g"), /proc/upper_match)
	var/c = replacetext(id("abcb"), regex("b"), /proc/upper_match)
	return "[a];[b];[c]"

// proc replacement arguments, null and number returns
/proc/t4()
	var/a = replacetext(id("x1y22"), regex("(\\d)(\\d)?", "g"), /proc/count_args)
	var/b = replacetext(id("abc"), regex("b"), /proc/give_null)
	var/c = replacetext(id("abc"), regex("b"), /proc/give_num)
	return "[a];[b];[c]"

// /regex vars text and flags
/proc/t5()
	var/regex/G = regex("b", "g")
	var/f1 = G.flags
	G.Find(id("abcb"))
	var/t1 = G.text
	var/regex/N = regex("b", "i")
	var/f2 = N.flags
	N.Find(id("xbx"))
	var/t2 = N.text
	var/regex/E = regex("b")
	var/f3 = E.flags
	return "[f1]|[t1]|[f2]|[isnull(t2)]:[t2]|[isnull(f3)]:[f3]"

// non-global Replace stores the result in text and sets index/next
/proc/t6()
	var/regex/R = regex("b")
	var/out = R.Replace(id("abcb"), "X")
	return "[out]|[R.text]|[R.index]|[R.next]|[R.match]"

// global Replace leaves which state behind
/proc/t7()
	var/regex/R = regex("b", "g")
	var/out = R.Replace(id("abcb"), "X")
	return "[out]|[isnull(R.text)]:[R.text]|[R.index]|[R.next]"

// Replace with a proc through the regex method
/proc/t8()
	var/regex/R = regex("(a)(x)?")
	return R.Replace(id("bab"), /proc/count_args)

// Escaped angle brackets are literals in DM's regex dialect, not word edges.
/proc/t9()
	var/regex/R = regex(@"(\<\/?mark\>)", "g")
	return R.Replace(id("mark <mark>hello</mark> mark"), "")

// The same escapes are literal inside lookarounds and character classes.
/proc/t10()
	var/regex/R = regex(@"(?<=\<mark\>).*?(?=\<\/mark\>)", "g")
	var/regex/C = regex(@"[\<\>]", "g")
	var/a = R.Replace(id("<mark>hello</mark>"), /proc/upper_match)
	var/b = C.Replace(id("<>x<>"), "-")
	return "[a]|[b]"

// Escaping '<' must not create lookbehind syntax where there was none.
/proc/t11()
	try
		var/regex/R = regex(@"(?\<=x)y")
		return 0
	catch(var/exception/E)
		return 1
