// icon.Turn sampling map, a measurement tool outside the differential suite (rustyond
// does not match it yet). Each source pixel has a unique colour (r = 7x+1, g = 7y+1 in
// image coordinates, y down), so the turned icon names the source pixel of every
// destination pixel: "sx,sy", "--" for transparent, "{#rrggbb}" for a blended pixel.
// Run: dm.exe turnmap.dme, then dd.exe turnmap.dmb -trusted from this folder; it writes
// oracle_turnmap.txt (T<n>=rows top to bottom, "/" between rows). Compare with
// byond-dmb.exe turnmap.dmb --auto --quiet --exec <proc index of tN>.

/world
	name = "turnmap probe"

/proc/map(file, angle, aa = 0)
	var/icon/I = icon(file)
	if (aa)
		I.Turn(angle, 1)
	else
		I.Turn(angle)
	var/n = I.Width()
	var/list/rows = list()
	for (var/y in n to 1 step -1)
		var/list/row = list()
		for (var/x in 1 to n)
			var/p = I.GetPixel(x, y)
			if (isnull(p))
				row += "--"
				continue
			var/list/c = rgb2num(p)
			if ((c[1] - 1) % 7 == 0 && (c[2] - 1) % 7 == 0 && c[3] == 200 && (length(c) < 4 || c[4] == 255))
				row += "[(c[1] - 1) / 7],[(c[2] - 1) / 7]"
			else
				row += "{[p]}"
		rows += jointext(row, " ")
	return jointext(rows, "/")

/proc/t1()
	return map('u8.png', 30)
/proc/t2()
	return map('u8.png', 45)
/proc/t3()
	return map('u5.png', 30)
/proc/t4()
	return map('u5.png', 45)
/proc/t5()
	return map('u7.png', 30)
/proc/t6()
	return map('u6.png', 45)
/proc/t7()
	return map('u32.png', 30)
/proc/t8()
	return map('u32.png', 45)
/proc/t9()
	return map('u8.png', 135)
/proc/t10()
	return map('u8.png', 10)
/proc/t11()
	return map('u5.png', 30, 1)
/proc/t12()
	return map('u8.png', 45, 1)
/proc/t13()
	return map('u8.png', -30)
/proc/t14()
	return map('u7.png', 60)
/proc/t15()
	return map('u8.png', 1)
/proc/t16()
	return map('u5.png', 90.5)

/proc/same(a, b)
	return map('u32.png', a) == map('u32.png', b)
/proc/t17()
	var/list/out = list()
	for (var/a in list(30.4, 30.5, 30.6, 29.5, -30.4, -30.5, -30.6, 90.5, 89.5, 45.2, 44.8, 0.6, 359.6))
		var/f = round(a)
		out += "[a]:[same(a, f) ? "floor" : ""][same(a, f + 1) ? "ceil" : ""][same(a, a < 0 ? f + 1 : f) ? "trunc" : ""]"
	return jointext(out, ",")
