// generator() and /generator: descriptions, argument handling, and Rand() formulas.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
//
// rustyond's random stream is not dd.exe's, so the Rand() checks are self-consistent:
// after rand_seed(s), G.Rand() is compared with a formula over plain rand() draws from
// the same seed. dd.exe answers 1 for each formula, which pins down both the formula
// and the order of draws; rustyond must answer 1 too.

/world
	name = "generator probe"
	tick_lag = 1

/proc/close(a, b)
	return abs(a - b) <= 0.0005 * max(1, abs(b))

/proc/vclose(vector/v, x, y, z)
	return close(v.x, x) && close(v.y, y) && close(v.z, z)

/proc/shape(x)
	if (isnull(x)) return "null"
	if (isnum(x)) return "num:[x]"
	if (istext(x)) return "text:[x]"
	if (istype(x, /vector))
		var/vector/v = x
		return "vec[v.len]:[v.x],[v.y],[v.z]"
	if (islist(x))
		var/list/L = x
		return "list[L.len]:[jointext(L, ",")]"
	return "other:[x]"

/proc/tryrand(type, a, b, r)
	try
		var/generator/G = generator(type, a, b, r)
		return shape(G.Rand())
	catch (var/exception/e)
		return "ERR:[e.name]"

/proc/describe(type, a, b, r)
	try
		return "[generator(type, a, b, r)]"
	catch (var/exception/e)
		return "ERR:[e.name]"

// Identity of the datum.
/proc/t1()
	var/generator/G = generator("num", 1, 2)
	return "[G]|[G.type]|[G.parent_type]|[istype(G, /generator)]|[istype(G, /datum)]|[length(G.vars)]|[G._binobj]"

// Descriptions.
/proc/t2()
	return "[describe("num", 1.5, -2, NORMAL_RAND)] ~ [describe("vector", vector(1,2), vector(3,4,5), LINEAR_RAND)] ~ [describe("box", vector(1,2), vector(3,4), SQUARE_RAND)] ~ [describe("circle", 1, 2)] ~ [describe("sphere", 1, 2)]"
/proc/t3()
	return "[describe("square", 1, 2)] ~ [describe("cube", vector(1,2,3), 2)] ~ [describe("color", "#ff0000", "#00ff00")] ~ [describe("num", 1)] ~ [describe("num")] ~ [describe("num", 1, 2, 7)] ~ [describe("vector", list(1,2), list(3,4))]"
/proc/t4()
	return "[describe("color", 5, 5)] ~ [describe("color", null, null)] ~ [describe("color", "5", "5")] ~ [describe("color", list(1,2), list(1,2))] ~ [describe("num", "5", list(1))] ~ [describe(5, 0, 1)] ~ [describe(null, 0, 1)]"
/proc/t5()
	return "[describe("bogus", 0, 1)] ~ [describe("", 0, 1)] ~ [describe("NUM", 0, 1)] ~ [describe("box", 5, 5)] ~ [describe("box", "#ff0000", null)] ~ [describe("box", null, vector(1,2))]"

// Degenerate ranges give the end itself.
/proc/t6()
	return "[tryrand("num", 5, 5)]|[tryrand("num", -3, -3, NORMAL_RAND)]|[tryrand("num", 2, 2, LINEAR_RAND)]|[tryrand("num", 7, 7, SQUARE_RAND)]"
/proc/t7()
	return "[tryrand("vector", vector(1,2), vector(1,2))]|[tryrand("vector", vector(1,2,3), vector(1,2,3))]|[tryrand("box", vector(4,5), vector(4,5))]|[tryrand("box", vector(4,5,6), vector(4,5,6))]|[tryrand("box", null, null)]"
/proc/t8()
	return "[tryrand("color", "#ff0000", "#ff0000")]|[tryrand("color", "#ff000080", "#ff000080")]|[tryrand("num", vector(1,2), vector(1,2))]|[tryrand("vector", 1, 1)]|[tryrand("circle", 5, 5) != null]"
/proc/t9()
	var/generator/G = new /generator("num", 3, 3)
	var/generator/H = new /generator
	return "[G.Rand()]|[H]|[isnum(H.Rand())]|[isnum(generator(null, 1, 1).Rand())]"

// Rand() against rand() draws from the same seed, for many seeds.
/proc/check(type, a, b, r, kind)
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/generator/G = generator(type, a, b, r)
		var/v = G.Rand()
		rand_seed(seed)
		var/r1 = rand()
		var/r2 = rand()
		var/r3 = rand()
		var/ok = 0
		switch (kind)
			if ("uniform")
				ok = close(v, a + (b - a) * r1)
			if ("linear")
				var/lo = min(a, b)
				var/hi = max(a, b)
				var/m = sqrt(lo*lo + (hi*hi - lo*lo) * r1)
				if (hi <= 0) m = -m
				ok = close(v, a + (b - a) * ((m - lo) / (hi - lo)))
			if ("square")
				var/lo = min(a, b)
				var/hi = max(a, b)
				var/m = (abs(lo)**3 + (abs(hi)**3 - abs(lo)**3) * r1) ** (1/3)
				if (hi <= 0) m = -m
				ok = close(v, a + (b - a) * ((m - lo) / (hi - lo)))
			if ("vector")
				var/vector/A = a
				var/vector/B = b
				ok = vclose(v, A.x + (B.x - A.x) * r1, A.y + (B.y - A.y) * r1, A.z + (B.z - A.z) * r1)
			if ("box")
				var/vector/A = a
				var/vector/B = b
				ok = vclose(v, A.x + (B.x - A.x) * r1, A.y + (B.y - A.y) * r2, A.z + (B.z - A.z) * r3)
			if ("box2")
				var/vector/A = a
				var/vector/B = b
				ok = vclose(v, A.x + (B.x - A.x) * r1, A.y + (B.y - A.y) * r2, 0)
			if ("square_shape")
				var/m = a + (b - a) * r1
				var/p = r2 * 4
				var/side = round(p)
				var/s = 2 * (p - side) - 1
				var/list/xy = list(list(s, -1), list(-s, 1), list(1, s), list(-1, -s))[side + 1]
				ok = vclose(v, xy[1] * m, xy[2] * m, 0)
			if ("cube_shape")
				var/m = a + (b - a) * r1
				var/p = r2 * 6
				var/face = round(p)
				var/s = 2 * (p - face) - 1
				var/u = 2 * r3 - 1
				var/list/c = list(list(s, u, 1), list(-s, -u, -1), list(s, 1, u), list(-s, -1, -u), list(1, u, s), list(-1, -u, -s))[face + 1]
				ok = vclose(v, c[1] * m, c[2] * m, c[3] * m)
			if ("circle_shape")
				var/vector/V = v
				var/m = a + (b - a) * r1
				var/x = 2 * r2 - 1
				var/y = 2 * r3 - 1
				var/l = sqrt(x*x + y*y)
				// Only the first candidate is checked here; a rejected one shifts by one draw.
				ok = (l > 1 || l == 0) ? close(sqrt(V.x*V.x + V.y*V.y), m) : vclose(V, x / l * m, y / l * m, 0)
			if ("color")
				var/list/A = rgb2num(a)
				var/list/B = rgb2num(b)
				ok = (v == rgb(round(A[1] + (B[1] - A[1]) * r1), round(A[2] + (B[2] - A[2]) * r1), round(A[3] + (B[3] - A[3]) * r1)))
		if (!ok)
			return "seed [seed]: [shape(v)] r=[r1],[r2],[r3]"
	return 1

/proc/t10()
	return "[check("num", 10, 20, null, "uniform")]|[check("num", 20, 10, null, "uniform")]|[check("num", -5, 7, UNIFORM_RAND, "uniform")]"
/proc/t11()
	return "[check("num", 10, 20, LINEAR_RAND, "linear")]|[check("num", 20, 10, LINEAR_RAND, "linear")]|[check("num", -20, -10, LINEAR_RAND, "linear")]|[check("num", 0, 20, LINEAR_RAND, "linear")]|[check("num", -20, 0, LINEAR_RAND, "linear")]"
/proc/t12()
	return "[check("num", 10, 20, SQUARE_RAND, "square")]|[check("num", -20, -10, SQUARE_RAND, "square")]|[check("num", 0, 20, SQUARE_RAND, "square")]"
/proc/t13()
	return "[check("vector", vector(0,0,0), vector(10,20,30), null, "vector")]|[check("box", vector(0,0,0), vector(10,20,30), null, "box")]|[check("box", vector(-1,5), vector(3,-2), null, "box2")]"
/proc/t14()
	return "[check("square", 10, 20, null, "square_shape")]|[check("cube", 10, 20, null, "cube_shape")]|[check("circle", 10, 20, null, "circle_shape")]"
/proc/t15()
	return "[check("color", "#000000", "#ffffff", null, "color")]|[check("color", "#ff8000", "#0040c0", null, "color")]"

// NORMAL_RAND: the logistic of sqrt(2) * erfinv(2r - 1), with Winitzki's erfinv.
/proc/t16()
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/generator/G = generator("num", 10, 20, NORMAL_RAND)
		var/v = G.Rand()
		rand_seed(seed)
		var/x = 2 * rand() - 1
		var/l = log(1 - x*x)
		var/first = 2 / (3.14159265 * 0.147) + l / 2
		var/e = sqrt(sqrt(first*first - l / 0.147) - first) * (x < 0 ? -1 : 1)
		var/t = 1 / (1 + (2.718281828 ** (-1.41421356 * e)))
		if (!close(v, 10 + 10 * t))
			return "seed [seed]: [v] vs [10 + 10 * t]"
	return 1

// Many draws stay in bounds.
/proc/t17()
	var/generator/G = generator("num", -2, 3)
	var/ok = 1
	for (var/i in 1 to 300)
		var/v = G.Rand()
		if (v < -2 || v > 3) ok = 0
	var/generator/C = generator("circle", 4, 5)
	for (var/i in 1 to 300)
		var/vector/v = C.Rand()
		var/r = sqrt(v.x*v.x + v.y*v.y)
		if (r < 3.999 || r > 5.001 || v.z != 0) ok = 0
	var/generator/S = generator("sphere", 4, 5)
	for (var/i in 1 to 300)
		var/vector/v = S.Rand()
		var/r = sqrt(v.x*v.x + v.y*v.y + v.z*v.z)
		if (r < 3.999 || r > 5.001) ok = 0
	return ok

// A colour-matrix generator interpolates all twenty values.
/proc/t18()
	rand_seed(3)
	var/generator/G = generator("color", list(1,0,0, 0,1,0, 0,0,1), list(0,0,0, 0,0,0, 0,0,0))
	var/list/M = G.Rand()
	rand_seed(3)
	var/r = rand()
	return "[length(M)]|[close(M[1], 1 - r)]|[M[2]]|[close(M[6], 1 - r)]|[M[16]]|[M[20]]"
