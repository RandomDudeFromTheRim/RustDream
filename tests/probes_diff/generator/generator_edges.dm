// generator Rand() edge cases: LINEAR/SQUARE over ranges that cross zero, the draws a
// degenerate range skips, and the range a vector generator distributes over.
// Self-consistent like generator.dm: dd.exe answers what these formulas say.

// LINEAR_RAND / SQUARE_RAND fraction of the way from lo to hi.
/proc/linfrac(u, lo, hi)
	if (hi < lo)
		var/t = lo
		lo = hi
		hi = t
	if (hi - lo < 0.0001) return u
	if (lo < 0)
		if (hi > 0)
			var/w = lo*lo / (hi*hi + lo*lo)
			if (w <= u)
				return sqrt((u - w) / (1 - w))
			return 1 - linfrac(1 - u / w, 0, -lo)
		return 1 - linfrac(1 - u, -hi, -lo)
	return (sqrt((hi*hi - lo*lo) * u + lo*lo) - lo) / (hi - lo)

/proc/sqfrac(u, lo, hi, absmode)
	if (hi < lo)
		var/t = lo
		lo = hi
		hi = t
	if (hi - lo < 0.0001) return u
	var/lo3 = 0
	var/hi3 = hi*hi*hi
	if (lo >= 0)
		lo3 = lo*lo*lo
	else
		if (hi <= 0) return 1 - sqfrac(1 - u, -hi, -lo, absmode)
		var/neg = absmode ? -(lo*lo*lo) : lo*lo*lo
		var/w = neg / (hi3 + neg)
		if (u < w) return 1 - sqfrac(1 - u / w, 0, -lo, absmode)
		lo = 0
		u = (u - w) / (1 - w)
	return (((hi3 - lo3) * u + lo3) ** (1/3) - lo) / (hi - lo)

/proc/numcheck(a, b, dist, absmode)
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/v = generator("num", a, b, dist).Rand()
		rand_seed(seed)
		var/r1 = rand()
		var/t = dist == LINEAR_RAND ? linfrac(r1, a, b) : sqfrac(r1, a, b, absmode)
		if (!close(v, a + (b - a) * t))
			return "seed [seed]: [v] r=[r1] want [a + (b - a) * t]"
	return 1

/proc/t19()
	return "[numcheck(-10, 10, LINEAR_RAND)]|[numcheck(-10, 20, LINEAR_RAND)]|[numcheck(20, -10, LINEAR_RAND)]|[numcheck(-30, 5, LINEAR_RAND)]"
/proc/t20()
	return "[numcheck(-10, 20, SQUARE_RAND, 0)]|[numcheck(-10, 20, SQUARE_RAND, 1)]|[numcheck(-20, 10, SQUARE_RAND, 0)]|[numcheck(-20, 10, SQUARE_RAND, 1)]|[numcheck(10, -20, SQUARE_RAND, 1)]"
/proc/t21()
	. = ""
	for (var/seed in 1 to 3)
		rand_seed(seed)
		var/v = generator("num", -10, 10, SQUARE_RAND).Rand()
		. += "[isnum(v)]:[v == v];"

// Which draw follows G.Rand(): its index in the seed's stream (0 = not in the first 8).
/proc/nextdraw(type, a, b, dist)
	var/out = ""
	for (var/seed in 1 to 12)
		rand_seed(seed)
		generator(type, a, b, dist).Rand()
		var/n = rand()
		rand_seed(seed)
		var/list/r = list()
		for (var/i in 1 to 8)
			r += rand()
		out += "[r.Find(n)]"
	return out

/proc/t22()
	return "[nextdraw("num", 5, 5)]|[nextdraw("num", 5, 5, LINEAR_RAND)]|[nextdraw("box", vector(0,0,0), vector(5,5,0))]|[nextdraw("box", vector(5,0,0), vector(5,10,0))]|[nextdraw("box", vector(1,2,3), vector(1,2,3))]|[nextdraw("vector", vector(1,2,3), vector(1,2,3))]"
/proc/t23()
	return "[nextdraw("square", 5, 5)]|[nextdraw("cube", 5, 5)]|[nextdraw("square", 5, 6)]|[nextdraw("cube", 5, 6)]"

// circle/sphere with a == b: which draw starts the direction (0 or 1).
/proc/shapecheck(type, m)
	var/out = ""
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/vector/v = generator(type, m, m).Rand()
		rand_seed(seed)
		var/list/r = list()
		for (var/i in 1 to 4)
			r += rand()
		var/res = "?"
		for (var/off in 0 to 1)
			var/x = 2 * r[1 + off] - 1
			var/y = 2 * r[2 + off] - 1
			var/z = type == "sphere" ? 2 * r[3 + off] - 1 : 0
			var/l = sqrt(x*x + y*y + z*z)
			if (l > 0 && l <= 1 && vclose(v, x / l * m, y / l * m, z / l * m))
				res = "[off]"
		out += res
	return out

/proc/t24()
	return "[shapecheck("circle", 5)]|[shapecheck("sphere", 5)]"

// vector with LINEAR/SQUARE: m = range max(|x|,|y|,|z|) of each end, u = range 0..1.
/proc/vecdist(dist, list/A, list/B)
	var/vector/VA = vector(A[1], A[2], A[3])
	var/vector/VB = vector(B[1], B[2], B[3])
	var/lo = max(abs(A[1]), abs(A[2]), abs(A[3]))
	var/hi = max(abs(B[1]), abs(B[2]), abs(B[3]))
	var/res = ""
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/vector/v = generator("vector", VA, VB, dist).Rand()
		rand_seed(seed)
		var/r1 = rand()
		var/t1 = dist == LINEAR_RAND ? linfrac(r1, lo, hi) : sqfrac(r1, lo, hi, 1)
		var/t2 = dist == LINEAR_RAND ? linfrac(r1, 0, 1) : sqfrac(r1, 0, 1, 1)
		if (vclose(v, A[1] + (B[1] - A[1]) * t1, A[2] + (B[2] - A[2]) * t1, A[3] + (B[3] - A[3]) * t1))
			res += "m"
		else if (vclose(v, A[1] + (B[1] - A[1]) * t2, A[2] + (B[2] - A[2]) * t2, A[3] + (B[3] - A[3]) * t2))
			res += "u"
		else
			res += "?"
	return res

/proc/t25()
	return "[vecdist(LINEAR_RAND, list(10,0,0), list(20,5,0))]|[vecdist(SQUARE_RAND, list(10,0,0), list(20,5,0))]|[vecdist(LINEAR_RAND, list(-10,3,0), list(4,-20,0))]"
