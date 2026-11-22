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

/proc/sqfrac(u, lo, hi)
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
		if (hi <= 0) return 1 - sqfrac(1 - u, -hi, -lo)
		// lo^3 keeps its sign, so the split point w is negative and u never takes the
		// lower branch; a symmetric range divides by zero (NaN, t21).
		var/neg = lo*lo*lo
		var/w = neg / (hi3 + neg)
		if (u < w) return 1 - sqfrac(1 - u / w, 0, -lo)
		lo = 0
		u = (u - w) / (1 - w)
	return (((hi3 - lo3) * u + lo3) ** (1/3) - lo) / (hi - lo)

/proc/numcheck(a, b, dist)
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/v = generator("num", a, b, dist).Rand()
		rand_seed(seed)
		var/r1 = rand()
		var/t = dist == LINEAR_RAND ? linfrac(r1, a, b) : sqfrac(r1, a, b)
		if (!close(v, a + (b - a) * t))
			return "seed [seed]: [v] r=[r1] want [a + (b - a) * t]"
	return 1

/proc/t19()
	return "[numcheck(-10, 10, LINEAR_RAND)]|[numcheck(-10, 20, LINEAR_RAND)]|[numcheck(20, -10, LINEAR_RAND)]|[numcheck(-30, 5, LINEAR_RAND)]"
/proc/t20()
	return "[numcheck(-10, 20, SQUARE_RAND)]|[numcheck(-20, 10, SQUARE_RAND)]|[numcheck(10, -20, SQUARE_RAND)]|[numcheck(-1, 30, SQUARE_RAND)]"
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

// circle/sphere with a == b: does the direction start at the seed's first draw
// ("skip": no radius draw) or its second ("draw")? Rejected candidates slide by one.
/proc/shape_from(type, m, list/r, start)
	var/k = start
	var/x = 2 * r[k] - 1
	var/y = 2 * r[k + 1] - 1
	var/z = type == "sphere" ? 2 * r[k + 2] - 1 : 0
	var/n = type == "sphere" ? 3 : 2
	while (k < 20)
		var/l = sqrt(x*x + y*y + z*z)
		if (l >= 0.0001 && l <= 1)
			return vector(x / l * m, y / l * m, z / l * m)
		x = y
		if (n == 3)
			y = z
			z = 2 * r[k + 3] - 1
		else
			y = 2 * r[k + 2] - 1
		k++
	return null

/proc/shapecheck(type, m)
	var/skip = 1
	var/draw = 1
	for (var/seed in 1 to 40)
		rand_seed(seed)
		var/vector/v = generator(type, m, m).Rand()
		rand_seed(seed)
		var/list/r = list()
		for (var/i in 1 to 24)
			r += rand()
		var/vector/a = shape_from(type, m, r, 1)
		var/vector/b = shape_from(type, m, r, 2)
		if (!a || !vclose(v, a.x, a.y, a.z)) skip = 0
		if (!b || !vclose(v, b.x, b.y, b.z)) draw = 0
	return "[skip ? "skip" : ""][draw ? "draw" : ""]"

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
		var/t1 = dist == LINEAR_RAND ? linfrac(r1, lo, hi) : sqfrac(r1, lo, hi)
		var/t2 = dist == LINEAR_RAND ? linfrac(r1, 0, 1) : sqfrac(r1, 0, 1)
		if (vclose(v, A[1] + (B[1] - A[1]) * t1, A[2] + (B[2] - A[2]) * t1, A[3] + (B[3] - A[3]) * t1))
			res += "m"
		else if (vclose(v, A[1] + (B[1] - A[1]) * t2, A[2] + (B[2] - A[2]) * t2, A[3] + (B[3] - A[3]) * t2))
			res += "u"
		else
			res += "?"
	return res

/proc/t25()
	return "[vecdist(LINEAR_RAND, list(10,0,0), list(20,5,0))]|[vecdist(SQUARE_RAND, list(10,0,0), list(20,5,0))]|[vecdist(LINEAR_RAND, list(-10,3,0), list(4,-20,0))]"

// parent_type of the other built-in datums (root_parented_datum covers only
// /generator and /particles).
/proc/t26()
	var/list/out = list()
	out += "[(new /sound).parent_type]"
	out += "[(new /regex("a")).parent_type]"
	out += "[(new /database).parent_type]"
	out += "[(new /exception).parent_type]"
	out += "[(new /savefile).parent_type]"
	out += "[(new /mutable_appearance).parent_type]"
	out += "[(new /image).parent_type]"
	out += "[(new /datum).parent_type]"
	out += "[(new /particles).parent_type]"
	return jointext(out, ",")

// Two generators with the same arguments: their native values compare equal or not.
/proc/t27()
	var/generator/G = generator("num", 1, 2)
	var/generator/H = generator("num", 1, 2)
	var/generator/K = generator("num", 1, 3)
	return "[G._binobj == H._binobj]|[G._binobj == K._binobj]|[G == H]|[G._binobj == G._binobj]"

/generator/sub

// rand() of a /generator datum, and a /generator subtype.
/proc/t28()
	var/generator/G = generator("num", 10, 20)
	rand_seed(7)
	var/a = rand(G)
	rand_seed(7)
	var/b = G.Rand()
	var/generator/sub/S = new /generator/sub("num", 1, 2, LINEAR_RAND)
	rand_seed(7)
	var/c = S.Rand()
	rand_seed(7)
	var/d = rand(S)
	return "[a == b]|[isnum(a)]|[S]|[S.type]|[c == d]|[istype(S, /generator)]"
