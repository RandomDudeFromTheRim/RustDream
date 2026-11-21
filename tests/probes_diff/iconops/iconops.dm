// icon.DrawBox, icon.SetIntensity, the two-argument icon.Blend, icon.IconStates and
// icon_states(icon, mode). Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "iconops probe"
	tick_lag = 1

/proc/pixels(icon/I, state = null, dir = SOUTH, frame = 0)
	var/list/out = list()
	for(var/y = I.Height(), y >= 1, y--)
		for(var/x = 1, x <= I.Width(), x++)
			out += "[I.GetPixel(x, y, state, dir, frame) || "-"]"
	return jointext(out, ",")

/proc/t1()
	var/icon/I = icon('grid.png')
	var/before = pixels(I)
	I.DrawBox("#ff0000", 1, 1, 2, 1)
	var/a = pixels(I)
	I.DrawBox(null, 3, 2)
	var/b = pixels(I)
	I.DrawBox("#00ff0080", 2, 2, 1, 1)
	var/c = pixels(I)
	I.DrawBox(rgb(1, 2, 3), 3, 1, 9, 9)
	var/d = pixels(I)
	return "[before]|[a]|[b]|[c]|[d]"

/proc/t2()
	var/icon/I = icon('variants.dmi')
	var/list/states = icon_states(I)
	I.DrawBox("#123456", 1, 1)
	var/list/out = list()
	for(var/s in states)
		out += "[s]:[I.GetPixel(1, 1, s)]:[I.GetPixel(1, 1, s, NORTH)]:[I.GetPixel(1, 1, s, NORTH, 2)]:[I.GetPixel(2, 2, s)]"
	return jointext(out, "|")

/proc/t3()
	var/icon/I = icon('grid.png')
	I.SetIntensity(2)
	var/a = pixels(I)
	var/icon/J = icon('grid.png')
	J.SetIntensity(0.5, 1, 2)
	var/b = pixels(J)
	var/icon/K = icon('grid.png')
	K.SetIntensity(0)
	var/c = pixels(K)
	return "[a]|[b]|[c]"

/proc/t4()
	var/icon/I = icon('grid.png')
	I.Blend(icon('grid.png'), ICON_ADD)
	var/a = pixels(I)
	var/icon/J = icon('grid.png')
	J.Blend("#808080", ICON_MULTIPLY)
	var/b = pixels(J)
	var/icon/K = icon('grid.png')
	K.Blend("#ff000080", ICON_OVERLAY)
	var/c = pixels(K)
	var/icon/L = icon('grid.png')
	L.Blend(rgb(10, 20, 30), ICON_SUBTRACT)
	var/d = pixels(L)
	return "[a]|[b]|[c]|[d]"

/proc/t5()
	var/icon/I = icon('variants.dmi')
	var/list/a = I.IconStates()
	var/list/b = icon_states(I)
	var/list/c = icon_states(I, 0)
	var/list/d = icon_states(I, 1)
	var/list/e = icon_states(I, 2)
	var/list/f = icon_states('variants.dmi', 1)
	var/list/g = icon_states('grid.png', 2)
	return "[jointext(a, ",")]|[jointext(b, ",")]|[jointext(c, ",")]|[jointext(d, ",")]|[jointext(e, ",")]|[jointext(f, ",")]|[jointext(g, ",")]:[length(g)]"
