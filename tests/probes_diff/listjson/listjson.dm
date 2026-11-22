// list Find/Join, clamp, jointext, json_encode/decode
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Arguments go through id() so dm.exe cannot fold the calls at compile time.

/world
	name = "listjson probe"
	tick_lag = 1

/proc/id(x)
	return x

/proc/inf()
	return id(1e30) * id(1e30)

/proc/nan()
	return inf() - inf()

// Newlines and tabs as visible markers: the oracle file is one check per line.
/proc/flat(t)
	return replacetext(replacetext(t, "\n", "~n"), "\t", "~t")

/proc/try_decode(t)
	try
		var/v = json_decode(t)
		if (islist(v))
			return "list:[json_encode(v)]"
		if (isnull(v))
			return "null"
		if (istext(v))
			return "'[v]'"
		return "[v]"
	catch(var/exception/e)
		return "ERR:[e.name]"

// list.Find with End
/proc/t1()
	var/list/L = list(1, 2, 3, 2, 1)
	return "[L.Find(2, 3)],[L.Find(2, 1, 2)],[L.Find(2, 1, 3)],[L.Find(1, 2, 5)],[L.Find(1, 2, 0)],[L.Find(1, 2, 6)],[L.Find(3, 4)],[L.Find(1, -2)]"

// list.Join with Start/End and glue types
/proc/t2()
	var/list/L = list("a", "b", "c", "d")
	return "[L.Join(",", 2, 4)];[L.Join(",", -2)];[L.Join(5)];[L.Join(null)];[L.Join("-", 3)];[jointext(L, ",", 2, 4)];[jointext(L, ",", -2)]"

// jointext of an alist joins the keys
/proc/t3()
	var/alist/A = alist("a" = 1, "b" = 2, "c" = 3)
	return "[jointext(A, ",")];[jointext(A, "-", 2)]"

// clamp of a list clamps every element in place
/proc/t4()
	var/list/L = list(-5, 3, 50, 7.5)
	var/list/R = clamp(L, 0, 10)
	return "[R == L],[jointext(L, ",")]"

// clamp with swapped bounds and plain numbers
/proc/t5()
	return "[clamp(id(5), 10, 0)],[clamp(id(-1), 0, 10)],[clamp(id(11), 0, 10)]"

// json_encode NaN and infinity
/proc/t6()
	return json_encode(list(nan(), inf(), -inf(), 1))

// json_encode number precision
/proc/t7()
	return json_encode(list(1234567, 0.1, 1/3, 1e20, 16777217, 123456.7, -0.5, 2.5e-7, 999999.7, 100))

// json_encode self-reference prints null at the nested point
/proc/t8()
	var/list/L = list(1, null)
	L[2] = L
	var/list/M = list("x" = 1)
	M["self"] = M
	var/list/N = list(1)
	var/list/inner = list(N, N)
	return "[json_encode(L)];[json_encode(M)];[json_encode(inner)]"

// json_encode of a matrix
/proc/t9()
	return "[json_encode(matrix(1, 2, 3, 4, 5, 6))];[json_encode(list(matrix()))]"

// json_encode pretty print is a bit flag
/proc/t10()
	var/list/L = list(1, list(2, 3), list())
	return "[flat(json_encode(L, 1))]|[flat(json_encode(L, 3))]|[flat(json_encode(L, 5))]|[flat(json_encode(L, 2))]|[flat(json_encode(L, 0))]"

// pretty print of an object, NaN and a matrix
/proc/t11()
	var/list/L = list("a" = 1, "b" = list("c" = nan()), "m" = matrix(), "e" = list())
	return flat(json_encode(L, 1))

// json_decode of a non-text value
/proc/t12()
	return "[try_decode(id(5))];[try_decode(id("\[1,2\]"))];[try_decode(id(2.5))]"

// values_sum over an assoc list
/proc/t13()
	var/list/L = list("a" = 1, "b" = 2.5, "c")
	var/alist/A = alist("x" = 4, "y" = 5)
	return "[values_sum(L)],[values_sum(A)],[values_sum(list())]"

// pretty print of every special number
/proc/t14()
	return flat(json_encode(list(nan(), -nan(), inf(), -inf(), 0.5), 1))

// non-pretty encode of a positive NaN
/proc/t15()
	return json_encode(list(-nan()))

// json_decode of empty input. Other parse errors ("Unknown value at x (character 1)",
// "Unterminated array at  (character 4)") and trailing text ("[1,2] x" decodes as
// null) are a Known gap in docs/RUNTIME-STATUS.md.
/proc/t16()
	return "[try_decode(id(""))];[try_decode(id("  "))];[try_decode(id(null))]"

// json_encode integer range printed in full
/proc/t17()
	return json_encode(list(1e7, 1e8, 123456789, 2**31, 2**32, 1e15, 1e16, -1234567, 4294967296 * 1024))
