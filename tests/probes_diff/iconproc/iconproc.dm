// icon Turn, Flip, SwapColor, Blend modes and other transforms pixel for pixel
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "iconproc probe"
	tick_lag = 1

/proc/px(icon/I, state, dir)
	var/list/pixels = list()
	for (var/y in 1 to I.Height())
		for (var/x in 1 to I.Width())
			var/p = I.GetPixel(x, y, state, dir)
			pixels += isnull(p) ? "-" : copytext(p, 2)
	return "[I.Width()]x[I.Height()]:[jointext(pixels, ",")]"

/proc/dirs(icon/I)
	return "[jointext(I.IconStates(), "+")]|S=[px(I, "d", SOUTH)]|N=[px(I, "d", NORTH)]|E=[px(I, "d", EAST)]|W=[px(I, "d", WEST)]|e=[px(I, "e", SOUTH)]"

/proc/turned(file, angle)
	var/icon/I = icon(file)
	I.Turn(angle)
	return px(I)

/proc/flipped(file, dir)
	var/icon/I = icon(file)
	I.Flip(dir)
	return px(I)

// Turn by right angles.
/proc/t1()
	return "[turned('sq.png', 90)]|[turned('sq.png', 180)]|[turned('sq.png', 270)]|[turned('sq.png', -90)]|[turned('sq.png', 360)]|[turned('sq.png', 0)]"
/proc/t2()
	return "[turned('sq.png', 450)]|[turned('sq.png', -270)]|[turned('sq.png', 89.6)]"
// Arbitrary angles where rustyond matches dd.exe. At most other angles some pixels
// differ (docs/RUNTIME-STATUS.md, Known gaps; tests/probes_icon/turnmap measures them).
/proc/t5()
	return turned('big.png', -10)
/proc/t7()
	return turned('big.png', 135)
// Non-square icons.
/proc/t8()
	return "[turned('rect.png', 90)]|[turned('rect.png', 180)]|[turned('rect.png', 45)]"

// Flip in every direction.
/proc/t9()
	return "[flipped('sq.png', NORTH)]|[flipped('sq.png', SOUTH)]|[flipped('sq.png', EAST)]|[flipped('sq.png', WEST)]"
/proc/t10()
	return "[flipped('sq.png', NORTHEAST)]|[flipped('sq.png', SOUTHWEST)]|[flipped('sq.png', NORTHWEST)]|[flipped('sq.png', SOUTHEAST)]"
/proc/t11()
	return "[flipped('rect.png', NORTH)]|[flipped('rect.png', EAST)]|[flipped('rect.png', NORTHEAST)]|[flipped('sq.png', 0)]"

// Turn and Flip on a directional DMI.
/proc/t12()
	var/icon/I = icon('dirs.dmi')
	var/before = dirs(I)
	I.Turn(90)
	return "[before]||[dirs(I)]"
/proc/t13()
	var/icon/I = icon('dirs.dmi')
	I.Flip(EAST)
	return dirs(I)

// SwapColor.
/proc/swapped(file, old, new_c)
	var/icon/I = icon(file)
	I.SwapColor(old, new_c)
	return px(I)
/proc/t15()
	return "[swapped('two.png', "#0a141e", "#ff0000")]|[swapped('two.png', "#0a141e5a", "#ff0000")]|[swapped('two.png', "#0a141e", "#ff000080")]"
/proc/t16()
	return "[swapped('two.png', "#0a141e", null)]|[swapped('two.png', "#0a141e5a", null)]|[swapped('two.png', "#0a141e", "#00000000")]|[swapped('sq.png', null, "#123456")]"
/proc/t17()
	return "[swapped('two.png', rgb(10,20,30), rgb(1,2,3))]|[swapped('two.png', "#0a141eff", "#ffffff")]|[swapped('two.png', "#0A141E", "#abcdef")]"

// Blend with icons, every mode, translucent source.
/proc/blended(mode, x, y)
	var/icon/I = icon('sq.png')
	I.Blend(icon('tr.png'), mode, x, y)
	return px(I)
/proc/t18()
	return "[blended(ICON_ADD, 1, 1)]|[blended(ICON_SUBTRACT, 1, 1)]"
// ICON_OVERLAY and ICON_UNDERLAY of a translucent source (t37 and t40 cover more offsets).
/proc/t19()
	return "[blended(ICON_MULTIPLY, 1, 1)]"
/proc/t20()
	return "[blended(ICON_AND, 1, 1)]|[blended(ICON_OR, 2, 1)]"
// Blend with a colour, every mode.
/proc/colour(mode, c)
	var/icon/I = icon('sq.png')
	I.Blend(c, mode)
	return px(I)
/proc/t21()
	return "[colour(ICON_ADD, "#40404080")]|[colour(ICON_SUBTRACT, "#404040")]|[colour(ICON_MULTIPLY, "#80ff4080")]"
/proc/t22()
	return "[colour(ICON_OVERLAY, "#ff000080")]|[colour(ICON_AND, "#ff000080")]|[colour(ICON_OR, "#ff000080")]|[colour(ICON_UNDERLAY, "#ff000080")]"
// Blend source off the edges and larger than the base.
/proc/t23()
	var/icon/J = icon('sq.png')
	J.Blend(icon('tr.png'), ICON_OVERLAY, 4, 4)
	return px(J)

// Scale with translucent pixels, up and down, odd ratios.
/proc/t26()
	var/icon/I = icon('sq.png')
	I.Scale(3, 3)
	var/icon/J = icon('sq.png')
	J.Scale(6, 5)
	var/icon/K = icon('big.png')
	K.Scale(3, 5)
	return "[px(I)]|[px(J)]|[px(K)]"

// Shift with wrap and without, translucent.
/proc/t27()
	var/icon/I = icon('sq.png')
	I.Shift(NORTHEAST, 1, 1)
	var/icon/J = icon('sq.png')
	J.Shift(WEST, 5)
	var/icon/K = icon('rect.png')
	K.Shift(SOUTH, 2, 1)
	return "[px(I)]|[px(J)]|[px(K)]"

// Crop beyond the edges.
/proc/t28()
	var/icon/I = icon('sq.png')
	I.Crop(-1, -1, 2, 6)
	return px(I)

// MapColors with translucent input.
/proc/t29()
	var/icon/I = icon('sq.png')
	I.MapColors(0.3,0.3,0.3, 0.59,0.59,0.59, 0.11,0.11,0.11, 0,0,0)
	var/icon/J = icon('sq.png')
	J.MapColors(1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,-1, 0,0,0,1)
	return "[px(I)]|[px(J)]"

// Width and Height after Turn of a non-square icon, and of an empty icon.
/proc/t30()
	var/icon/I = new
	I.Turn(90)
	I.Flip(NORTH)
	I.SwapColor("#000000", "#ffffff")
	return "[I.Width()]x[I.Height()]"

// SwapColor and the RGB of fully transparent pixels.
/proc/t31()
	return "[swapped('sq.png', "#0a9100", "#ffffff")]|[swapped('sq.png', "#0a910000", "#ffffff")]|[swapped('sq.png', null, null)]"

// Turn and Flip through the /icon datum procs (TurnOrFlipIcon, IconSwapColor opcodes).
/proc/t32()
	var/icon/I = new /icon('sq.png')
	I.Turn(90)
	var/icon/J = new /icon('sq.png')
	J.Flip(EAST)
	var/icon/K = new /icon('two.png')
	K.SwapColor("#0a141e", "#ff0000")
	return "[px(I)]|[px(J)]|[px(K)]"

// Aliasing: B = A, then a proc on A. Does B see the change, and what does the proc return?
/proc/alias(op)
	var/icon/A = icon('sq.png')
	var/icon/B = A
	var/before = px(B)
	var/r
	switch (op)
		if ("Turn") r = A.Turn(90)
		if ("Flip") r = A.Flip(EAST)
		if ("SwapColor") r = A.SwapColor("#0a9100", "#ffffff")
		if ("Scale") r = A.Scale(2, 2)
		if ("Crop") r = A.Crop(1, 1, 2, 2)
		if ("Shift") r = A.Shift(EAST, 1)
		if ("Blend") r = A.Blend("#ff0000", ICON_ADD)
		if ("Blend4") r = A.Blend(icon('tr.png'), ICON_OVERLAY, 2, 2)
		if ("MapColors") r = A.MapColors(0,1,0, 1,0,0, 0,0,1)
		if ("DrawBox") r = A.DrawBox("#ff0000", 1, 1)
		if ("SetIntensity") r = A.SetIntensity(2)
		if ("Insert") r = A.Insert(icon('tr.png'), "new")
	return "[op]:[px(B) == before ? "B-same" : "B-changed"]:[px(A) == px(B) ? "A=B" : "A!=B"]:[A == B]:[isnull(r) ? "null" : "[r]"]"

/proc/t33()
	return "[alias("Turn")]|[alias("Flip")]|[alias("SwapColor")]|[alias("Scale")]|[alias("Crop")]|[alias("Shift")]"
/proc/t34()
	return "[alias("Blend")]|[alias("Blend4")]|[alias("MapColors")]|[alias("DrawBox")]|[alias("SetIntensity")]|[alias("Insert")]"
// The same procs through an untyped var (a plain proc call, not the icon opcodes).
/proc/t35()
	var/icon/A = icon('sq.png')
	var/icon/B = A
	var/X = A
	var/before = px(B)
	var/r = X:Turn(90)
	var/s = px(B) == before
	X:Scale(2, 2)
	return "[s]:[px(B) == before]:[isnull(r)]:[px(B)]"
// An atom's icon does not follow later changes to the /icon it was set from.
/proc/t36()
	var/icon/A = icon('sq.png')
	var/obj/O = new
	O.icon = A
	var/before = px(icon(O.icon))
	A.Turn(90)
	A.Scale(2, 2)
	return "[px(icon(O.icon)) == before]:[px(icon(O.icon))]"

// ICON_OVERLAY and ICON_UNDERLAY of a translucent icon over translucent pixels.
/proc/t37()
	return "[blended(ICON_OVERLAY, 1, 1)]|[blended(ICON_UNDERLAY, 0, 0)]"

// Right-angle turns of odd sizes, and Turn(angle, 1): dd.exe ignores the antialias flag.
/proc/t38()
	return "[turned('tr.png', 90)]|[turned('tr.png', 270)]|[turned('tr.png', 180)]"
/proc/t39()
	var/icon/I = icon('big.png')
	I.Turn(135, 1)
	var/icon/J = icon('sq.png')
	J.Turn(90, 1)
	return "[px(I) == turned('big.png', 135)]|[px(J)]"
// ICON_OVERLAY and ICON_UNDERLAY at the offsets t23/t37 left out: each channel is
// rounded through the engine's alpha table term by term (FUN_10095880).
/proc/t40()
	return "[blended(ICON_OVERLAY, 0, 0)]|[blended(ICON_OVERLAY, 2, 2)]|[blended(ICON_OVERLAY, 2, 1)]|[blended(ICON_UNDERLAY, 1, 1)]|[blended(ICON_UNDERLAY, 2, 2)]|[blended(ICON_UNDERLAY, 1, 2)]"
// The same through A.vars["icon"]: the atom keeps a cache file there too.
/proc/t41()
	var/icon/A = icon('sq.png')
	var/obj/O = new
	O.vars["icon"] = A
	var/before = px(icon(O.icon))
	A.Turn(90)
	return "[O.icon == A]:[isicon(O.icon)]:[px(icon(O.icon)) == before]"
