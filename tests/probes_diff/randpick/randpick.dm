// rand ranges and weighted pick
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Random checks report the set of values seen or a range test, so they are
// stable from run to run.

/world
	name = "randpick probe"
	tick_lag = 1

/proc/id(x)
	return x

// Sorted distinct results of 600 calls of rand(lo, hi), or rand(hi) when lo is null.
/proc/seen(lo, hi)
	var/list/got = list()
	for (var/i in 1 to 600)
		var/v = isnull(lo) ? rand(hi) : rand(lo, hi)
		got["[v]"] = v
	var/list/nums = list()
	for (var/k in got)
		nums += got[k]
	sortTim(nums)
	return jointext(nums, ",")

/proc/sortTim(list/L)
	for (var/i in 1 to length(L))
		for (var/j in 1 to length(L) - i)
			if (L[j] > L[j + 1])
				L.Swap(j, j + 1)

// rand(H): 0 through H
/proc/t1()
	return "[seen(null, id(0))];[seen(null, id(1))];[seen(null, id(3))]"

// rand(L, H) with H < L, and equal bounds
/proc/t2()
	return "[seen(id(5), id(1))];[seen(id(3), id(3))];[seen(id(-2), id(1))]"

// rand() is in [0, 1)
/proc/t3()
	var/ok = 1
	for (var/i in 1 to 1000)
		var/r = rand()
		if (r < 0 || r >= 1)
			ok = 0
	return ok

// weighted pick: 10 to 90
/proc/t4()
	var/a = 0
	for (var/i in 1 to 3000)
		if (pick(10; "a", 90; "b") == "a")
			a++
	return a > 200 && a < 400

// weighted pick: zero weight never picked, default weight is 100
/proc/t5()
	var/zero = 0
	var/a = 0
	for (var/i in 1 to 3000)
		if (pick(0; "z", 100; "b") == "z")
			zero++
		if (pick(50; "a", "b") == "a")
			a++
	return "[zero],[a > 850 && a < 1150]"

// weighted pick over three values covers all of them
/proc/t6()
	var/list/got = list()
	for (var/i in 1 to 500)
		got[pick(prob(20); "x", prob(30); "y", prob(50); "z")] = 1
	return "[got["x"]],[got["y"]],[got["z"]]"

// weighted pick with expressions as values
/proc/t7()
	var/n = 0
	for (var/i in 1 to 200)
		n += pick(1; id(1), 1; id(1) + 1)
	return n >= 200 && n <= 400

// rand_seed makes rand reproducible
/proc/t8()
	rand_seed(42)
	var/list/out = list()
	for (var/i in 1 to 6)
		out += rand(1, 1000)
	out += rand()
	out += prob(50)
	return jointext(out, ",")

// rand_seed with weighted picks
/proc/t9()
	rand_seed(42)
	var/list/out = list()
	for (var/i in 1 to 12)
		out += pick(10; "a", 20; "b", 30; "c", 40; "d")
	return jointext(out, "")

// rand_seed with pick(list), prob, rand(H) and roll
/proc/t10()
	rand_seed(7)
	var/list/L = list()
	for (var/i in 1 to 1000)
		L += i
	var/list/out = list()
	for (var/i in 1 to 4)
		out += pick(L)
	for (var/i in 1 to 4)
		out += prob(37)
	for (var/i in 1 to 4)
		out += rand(id(100))
	out += roll(3, 6)
	out += roll("2d20")
	out += rand(id(1), id(6))
	return jointext(out, ",")

// rand() resolution: each value scaled by 2^24
/proc/t11()
	rand_seed(3)
	var/list/out = list()
	for (var/i in 1 to 40)
		out += num2text(rand() * 16777216, 12)
	return jointext(out, ",")
