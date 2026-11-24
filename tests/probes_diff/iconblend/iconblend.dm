// icon-with-icon Blend and icon(file, state) as byondcore does them (FUN_10095880,
// extractIcon): state pairing, growing dirs and frames, position, per-pixel ops,
// and what atom.icon = /icon keeps. Fixtures: fixtures.json, written by
// tools/scripts/make_dmi.py (src.dmi 4x4, mask.dmi 3x3, mask2.dmi 4x4).

/world
	name = "iconblend probe"
	tick_lag = 1

/proc/px(icon/I, state, dir, frame, moving)
	var/list/pixels = list()
	for (var/y in 1 to I.Height())
		for (var/x in 1 to I.Width())
			var/p = isnull(moving) ? I.GetPixel(x, y, state, dir, frame) : I.GetPixel(x, y, state, dir, frame, moving)
			pixels += isnull(p) ? "-" : copytext(p, 2)
	return jointext(pixels, ",")

/proc/states(icon/I)
	var/list/names = list()
	for (var/s in I.IconStates())
		names += "\[[s]\]"
	return jointext(names, "+")

// Every direction and both frames of the "" state.
/proc/alldirs(icon/I)
	var/list/out = list(states(I))
	for (var/d in list(SOUTH, NORTH, EAST, WEST))
		for (var/f in 1 to 2)
			out += "[d]/[f]=[px(I, "", d, f)]"
	return jointext(out, "|")

/proc/pair(mode)
	var/icon/S = icon('src.dmi', "")
	var/icon/M = icon('mask.dmi', "")
	S.Blend(M, mode)
	return S

// Two-argument form (opcode 0x0e0): extracted states are both "", so they pair;
// the 1-dir 1-frame source grows to the mask's 4 dirs and 2 frames.
/proc/t1()
	return alldirs(pair(ICON_MULTIPLY))
/proc/t2()
	return alldirs(pair(ICON_ADD))
/proc/t3()
	return alldirs(pair(ICON_SUBTRACT))
/proc/t4()
	return alldirs(pair(ICON_OVERLAY))
/proc/t5()
	return alldirs(pair(ICON_OR))
/proc/t6()
	return alldirs(pair(ICON_UNDERLAY))
/proc/t7()
	return alldirs(pair(ICON_AND))

// Positions: 4-argument form, explicit, negative, and nulls.
/proc/at(x, y)
	var/icon/S = icon('src.dmi', "")
	S.Blend(icon('mask.dmi', ""), ICON_MULTIPLY, x, y)
	return px(S, "", SOUTH, 1)
/proc/t8()
	return "[at(1, 1)]|[at(3, 2)]|[at(0, -1)]|[at(4, 4)]"
/proc/t9()
	var/icon/S = icon('src.dmi', "")
	S.Blend(icon('mask.dmi', ""), ICON_MULTIPLY, null, null)
	return px(S, "", SOUTH, 1)

// Whole files: states pair by name and movement flag, with the engine's fallbacks.
/proc/whole(mask)
	var/icon/S = icon('src.dmi')
	S.Blend(icon(mask), ICON_ADD)
	var/list/out = list(states(S))
	out += "a/S=[px(S, "a", SOUTH, 1, 0)]"
	out += "a/W=[px(S, "a", WEST, 1, 0)]"
	out += "am/S1=[px(S, "a", SOUTH, 1, 1)]"
	out += "am/N2=[px(S, "a", NORTH, 2, 1)]"
	out += "b/1=[px(S, "b", SOUTH, 1, 0)]"
	out += "b/2=[px(S, "b", SOUTH, 2, 0)]"
	out += "e/E2=[px(S, "", EAST, 2, 0)]"
	return jointext(out, "|")
/proc/t10()
	return whole('mask.dmi')
/proc/t11()
	return whole('mask2.dmi')

// icon(file, state): the name becomes "", both movement flags are kept when
// moving is null, and a given moving flag selects one and clears it.
/proc/t12()
	var/icon/A = icon('src.dmi', "a")
	var/icon/B = icon('src.dmi', "a", moving = 1)
	var/icon/C = icon('src.dmi', "a", moving = 0)
	var/icon/D = icon('src.dmi', "a", WEST)
	return "[states(A)]:[length(A.IconStates())]:[px(A, "", SOUTH, 1, 1)]:[px(A, "", NORTH, 1, 0)]|[states(B)]:[px(B, "", SOUTH, 1, 0)]|[states(C)]:[px(C, "", NORTH, 1, 0)]|[states(D)]:[px(D, "", SOUTH, 1, 0)]"

// The method-call path and the one-argument form.
/proc/t13()
	var/icon/S = icon('src.dmi', "")
	var/X = S
	X:Blend(icon('mask.dmi', ""), ICON_MULTIPLY)
	return px(S, "", SOUTH, 1)
/proc/t14()
	var/icon/S = icon('src.dmi', "")
	S.Blend(icon('mask.dmi', ""))
	return px(S, "", SOUTH, 1)

// atom.icon = /icon dumps it into the resource cache (DM reference, atom icon var).
/proc/t15()
	var/icon/I = pair(ICON_MULTIPLY)
	var/obj/O = new
	O.icon = I
	var/obj/P = new
	P.icon = pair(ICON_MULTIPLY)
	var/image/G = image(I)
	return "\[[O.icon]\]:[istype(O.icon, /icon)]:[isicon(O.icon)]:[isfile(O.icon)]:[O.icon == I]:[P.icon == O.icon]:[G.icon == O.icon]:[istype(G.icon, /icon)]:[alldirs(icon(O.icon)) == alldirs(I)]"
// The one-argument form with a colour, and a null function.
/proc/t16()
	var/icon/S = icon('src.dmi', "")
	S.Blend("#ff000080")
	var/icon/T = icon('src.dmi', "")
	T.Blend(icon('mask.dmi', ""), null)
	return "[px(S, "", SOUTH, 1)]|[px(T, "", SOUTH, 1)]"
// An /icon added to overlays becomes a cache file there too: a later change to
// the /icon doesn't reach the overlay.
/proc/t17()
	var/icon/I = icon('src.dmi', "")
	var/obj/O = new
	O.overlays += I
	var/before = px(icon(O.overlays[1]:icon), "", SOUTH, 1)
	I.Blend("#ff0000", ICON_ADD)
	return "[before == px(icon(O.overlays[1]:icon), "", SOUTH, 1)]:[isfile(O.overlays[1]:icon)]"

// Color strings Blend accepts: short hex, short hex with alpha, and HTML names.
/proc/t18()
	var/icon/S = icon('src.dmi', "")
	S.Blend("#fff", ICON_ADD)
	var/icon/T = icon('src.dmi', "")
	T.Blend("#f00f", ICON_ADD)
	var/icon/U = icon('src.dmi', "")
	U.Blend("white", ICON_ADD)
	return "[px(S, "", SOUTH, 1)]|[px(T, "", SOUTH, 1)]|[px(U, "", SOUTH, 1)]"
