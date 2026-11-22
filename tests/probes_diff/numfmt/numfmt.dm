// number formatting, trig, log, round, bit ops
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Arguments go through id() so dm.exe cannot fold the calls at compile time.

/world
	name = "numfmt probe"
	tick_lag = 1

/proc/id(x)
	return x

/proc/inf()
	return id(1e30) * id(1e30)

/proc/nan()
	return inf() - inf()

/proc/show(x)
	if (isnull(x))
		return "null"
	if (istext(x))
		return "'[x]'"
	return "[x]"

/proc/try_log1(x)
	try
		return show(log(x))
	catch(var/exception/e)
		return "ERR:[e.name]"

/proc/try_log2(b, x)
	try
		return show(log(b, x))
	catch(var/exception/e)
		return "ERR:[e.name]"

/proc/try_round(a, b)
	try
		return show(round(a, b))
	catch(var/exception/e)
		return "ERR:[e.name]"

// arctan(x): degrees
/proc/t1()
	return "[arctan(id(1))],[arctan(id(-1))],[arctan(id(0))],[arctan(id(1e10))],[arctan(id(0.5))],[arctan(id(-1e10))]"

// arctan(x, y): angle of the vector (x, y) in degrees
/proc/t2()
	return "[arctan(id(1), id(0))],[arctan(id(0), id(1))],[arctan(id(-1), id(0))],[arctan(id(0), id(-1))],[arctan(id(0), id(0))],[arctan(id(1e-11), id(1e-11))],[arctan(id(3), id(4))],[arctan(id(-1), id(-1))]"

// arctan of a vector and of other types
/proc/t3()
	return "[arctan(vector(1, 1))],[arctan(vector(0, 1))],[arctan(vector(-2, 0))],[arctan(vector(0, 0))],[arctan(id("abc"))],[arctan(id(null))]"

// text2num: strtod prefix rules
/proc/t4()
	var/list/inputs = list("12abc", " 5", "abc", "", "1e3", "-3.5x", "  -2", "+4", ".5", "5.", "1e", "1e+", "  ", "7 8", "0x1A", "1.5e2xyz", "--1", "- 1", "\t9")
	var/list/out = list()
	for (var/s in inputs)
		out += show(text2num(id(s)))
	return jointext(out, ",")

// text2num on infinity/nan words and non-text
/proc/t5()
	return "[show(text2num(id("inf")))],[show(text2num(id("nan")))],[show(text2num(id("infinity")))],[show(text2num(id(5)))],[show(text2num(id(null)))]"

// num2text default: 6 significant digits
/proc/t6()
	var/list/nums = list(1234567, 1/3, 123456, 0.0001, 0.00001, -0.5, 100, 1e20, 16777216, 1234567.5, 2.5e-7, 999999, 1000000)
	var/list/out = list()
	for (var/n in nums)
		out += num2text(id(n))
	return jointext(out, ",")

// num2text rounding carry into a new digit
/proc/t7()
	return "[num2text(id(999999.7))],[num2text(id(9999995))],[num2text(id(0.99999999))],[num2text(id(99.99), 3)],[num2text(id(9.96), 2)],[num2text(id(0.0000999999), 3)],[num2text(id(999.5), 3)],[id(999999.7)]"

// num2text sigfigs forms
/proc/t8()
	return "[num2text(id(12), 1)],[num2text(id(1234.5678), 8)],[num2text(id(1/3), 3)],[num2text(id(123456789), 12)],[num2text(id(0.5), 0)],[num2text(id(1.5), 1)]"

// num2text(N, Digits, Radix)
/proc/t9()
	return "[num2text(id(255), 4, 16)],[num2text(id(5), 3, 10)],[num2text(id(12.9), 1, 10)],[num2text(id(0), 0, 16)],[num2text(id(255), 1, 2)],[num2text(id(255), 10, 36)],[num2text(id(255), 0, 16)],[num2text(id(7), 1, 10)]"

// num2text radix with negatives and large values
/proc/t10()
	return "[num2text(id(-255), 4, 16)],[num2text(id(-12.9), 1, 10)],[num2text(id(2**33), 1, 16)],[num2text(id(-1), 1, 16)],[num2text(id(4294967295), 1, 16)],[num2text(id(-5), 4, 10)]"

// log(x) errors and values
/proc/t11()
	return "[try_log1(id(0))];[try_log1(id(-1))];[try_log1(id(2.5))];[try_log1(id(-0.125))];[try_log1(id(1))]"

// log(base, x) errors and values
/proc/t12()
	return "[try_log2(id(2), id(8))];[try_log2(id(2), id(0))];[try_log2(id(1), id(5))];[try_log2(id(0), id(5))];[try_log2(id(-2), id(5))];[try_log2(id(2), id(-1))];[try_log2(id(10), id(0.001))]"

// round(A, B): zero and infinite B
/proc/t13()
	return "[try_round(id(5), id(0))];[try_round(id(5.5), id(inf()))];[try_round(id(7), id(2))];[try_round(id(-7), id(2))];[try_round(id(5), id(-2))]"

// ~x masks to 24 bits
/proc/t14()
	return "[~id(0)],[~id(1)],[~id(16777215)],[~id(-1)],[~id(16777216)],[~id(2.7)]"

// << masks to 24 bits, >> is an unsigned 32-bit shift
/proc/t15()
	return "[id(1) << id(23)],[id(1) << id(24)],[id(3) << id(31)],[id(3) << id(33)],[id(-1) >> id(1)],[id(-8) >> id(1)],[id(16777216) >> id(1)],[id(5) >> id(33)],[id(-1) << id(0)]"

// &, |, ^ on large and negative numbers
/proc/t16()
	return "[id(2**31) & id(2**31)],[id(3000000000) | id(0)],[id(-1) & id(255)],[id(-1) ^ id(0)],[id(5) & id(3)],[id(5) | id(3)],[id(5) ^ id(3)],[id(2**32) | id(1)]"

// augmented shift assignments
/proc/t17()
	var/a = id(1)
	a <<= 24
	var/b = id(-1)
	b >>= 1
	var/c = id(3)
	c <<= 22
	return "[a],[b],[c]"

// arcsin/arccos out of range, tan in degrees
/proc/t18()
	return "[arcsin(id(2))],[arccos(id(-2))],[arcsin(id(0.5))],[arccos(id(0.5))],[tan(id(45))],[tan(id(-45))]"

// how | & ^ convert large, negative and fractional numbers
/proc/t19()
	var/list/xs = list(16777215, 16777216, 16777221, 2**30, 2**31 - 128, 2**31, 2**32, 3000000000, -1, -2, -16777216, -16777217, 1e10, 0.5, -0.5, -2**31, -3000000000)
	var/list/out = list()
	for (var/x in xs)
		out += "[id(x) | id(0)]/[id(x) & id(x)]/[id(x) ^ id(0)]/[~id(x)]/[id(x) >> id(0)]/[id(x) << id(0)]"
	return jointext(out, ",")

// x | 0 across the 32-bit boundaries, with the value itself
/proc/t20()
	var/list/xs = list(id(3) * id(1e9), -id(3) * id(1e9), 2.5e9, -2.5e9, 4e9, -4e9, 5e9, -5e9, -1e10, -2**31 - 256, 2**31 + 256, 4294967040, -4294967040, 2**33 + 512, -2**33 - 512)
	var/list/out = list()
	for (var/x in xs)
		out += "[num2text(x, 12)]=[id(x) | id(0)]"
	return jointext(out, ",")

// augmented bit operators on the same boundary values
/proc/t21()
	var/list/xs = list(16777215, 16777216, 2**31 - 128, 2**31, 3e9, -1, -8, -3e9, 0.5, -2**31)
	var/list/out = list()
	for (var/x in xs)
		var/a = id(x)
		a |= 0
		var/b = id(x)
		b &= id(x)
		var/c = id(x)
		c ^= 0
		var/d = id(x)
		d >>= 1
		var/e = id(x)
		e <<= 1
		var/g = id(x)
		g >>= 0
		out += "[a]/[b]/[c]/[d]/[e]/[g]"
	return jointext(out, ",")

// exact ties when rounding to the significant digits
/proc/t22()
	return "[num2text(id(2.5), 1)],[num2text(id(3.5), 1)],[num2text(id(0.125), 2)],[num2text(id(0.375), 2)],[num2text(id(1234565), 6)],[num2text(id(1234575), 6)],[num2text(id(-2.5), 1)],[id(0.0000125)],[num2text(id(12.5), 2)]"

// "[x]" integer range
/proc/t23()
	return "[id(16777216)],[id(16777218)],[id(-16777216)],[id(99999999)],[id(1e7)],[id(123456.5)],[id(-0.0001)],[id(1e-5)],[id(0.00012345678)]"

// num2text radix errors
/proc/t24()
	var/list/out = list()
	for (var/r in list(1, 37, 0, 2.5, 36, -16))
		try
			out += num2text(id(255), 2, r)
		catch(var/exception/e)
			out += "ERR:[e.name]"
	return jointext(out, ",")

// Embedded-expression formatting of a fraction, 1e7, -0, a list and null
// (ported from byond-re tests/smoke-sleep-order).
/proc/t26()
	return "num [1/3] [1e7] [-0] [list(1,2)] [null]|"

// num2text radix saturation and padding of the minus
/proc/t25()
	return "[num2text(id(999.23), 4, 10)],[num2text(id(-20), 5, 16)],[num2text(id(1e10), 0, 16)],[num2text(id(-1e10), 0, 16)],[num2text(id(-0.5), 3, 10)],[num2text(id(255), -3, 16)]"
