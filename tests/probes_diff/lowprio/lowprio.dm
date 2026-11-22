// |= on a datum with operator|=, replacetext End/negative positions and _char
// indexing, and transform aliasing, against dd.exe.
/datum/orable
	var/bits = 1

/datum/orable/proc/operator|=(b)
	bits |= b
	return src

/datum/orable2
	var/bits = 1

/datum/orable2/proc/operator|(b)
	var/datum/orable2/R = new
	R.bits = bits | b
	return R

/obj/lp

/proc/t1()
	var/datum/orable/A = new
	A |= 4
	var/datum/orable2/B = new
	var/datum/orable2/C = B
	C |= 8
	return "[A.bits]|[C.bits]|[C == B]"

/proc/t2()
	return "[replacetext("ab", "b", "X", 1, 2)]|[replacetext("abcb", "b", "X", 1, -1)]|[replacetext("abcb", "b", "X", 3)]|[replacetext("abcb", "b", "X", 1, 3)]|[replacetext("abcb", "b", "X", -2)]"

/proc/t3()
	var/s = "ébéb"
	return "[replacetext(s, "b", "X", 3)]|[replacetext_char(s, "b", "X", 3)]|[replacetext_char(s, "b", "X", 1, -1)]|[length(s)]|[length_char(s)]"

/proc/t4()
	var/obj/lp/A = new
	var/matrix/M = matrix()
	A.transform = M
	M.Scale(2)
	var/matrix/T = A.transform
	T.Scale(3)
	A.transform = T
	. = "[M.a]|[A.transform.a]|[T == M]"
	// The read now copies as dd.exe does; transformread T1-T11 pins the behaviour.
	del(A)

/proc/t5()
	return "[replacetextEx("aBab", "b", "X")]|[replacetext("aBab", "b", "X")]|[replacetext("abc", "", "-")]"

/world/New()
	var/out = ""
	for (var/i in 1 to 5)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_lowprio.txt")
