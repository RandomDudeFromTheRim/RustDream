// animate() end state, chaining, flags and errors
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// animate() sets the vars at once on the server; the steps only reach clients.

/world
	name = "animate probe"
	tick_lag = 1
	maxx = 3
	maxy = 3
	maxz = 1

/obj/thing
	icon_state = "a"

/datum/plain

/proc/mk()
	return new /obj/thing(locate(1,1,1))

/proc/tr(matrix/M)
	return "[M.a],[M.b],[M.c],[M.d],[M.e],[M.f]"

/proc/err(x)
	if (istype(x, /exception))
		var/exception/e = x
		return "ERR:[copytext(e.name, 1, 22)]"
	return "ok:[x]"

// One var: the final value is readable at once.
/proc/t1()
	var/obj/O = mk()
	var/r = animate(O, alpha = 0, time = 5)
	return "[O.alpha]|[isnull(r)]"

// Several vars in one step.
/proc/t2()
	var/obj/O = mk()
	animate(O, alpha = 10, pixel_x = 7, pixel_y = -3, layer = 5, time = 5)
	return "[O.alpha],[O.pixel_x],[O.pixel_y],[O.layer]"

// Chained steps without an object apply to the last object, each at once.
/proc/t3()
	var/obj/O = mk()
	animate(O, alpha = 10, time = 5, loop = 3)
	animate(alpha = 20, time = 5)
	animate(pixel_x = 4, time = 5)
	return "[O.alpha],[O.pixel_x]"

// ANIMATION_RELATIVE adds numbers.
/proc/t4()
	var/obj/O = mk()
	O.pixel_x = 5
	O.alpha = 100
	O.layer = 2
	animate(O, pixel_x = 3, alpha = -20, layer = 1, time = 5, flags = ANIMATION_RELATIVE)
	return "[O.pixel_x],[O.alpha],[O.layer]"

// ANIMATION_RELATIVE multiplies transforms.
/proc/t5()
	var/obj/O = mk()
	O.transform = matrix(2, 0, 0, 0, 2, 0)
	animate(O, transform = matrix(1, 0, 5, 0, 1, 6), time = 5, flags = ANIMATION_RELATIVE)
	return tr(O.transform)

// Plain transform.
/proc/t6()
	var/obj/O = mk()
	animate(O, transform = turn(matrix(), 90), time = 5)
	return tr(O.transform)

// transform = null resets.
/proc/t7()
	var/obj/O = mk()
	O.transform = matrix(2, 0, 0, 0, 2, 0)
	animate(O, transform = null, time = 5)
	return tr(O.transform)

// animate(O) stops; vars keep their final values.
/proc/t8()
	var/obj/O = mk()
	animate(O, alpha = 30, time = 50)
	animate(O)
	return "[O.alpha]"

// An associative list in place of the vars.
/proc/t9()
	var/obj/O = mk()
	animate(O, list("alpha" = 40, "pixel_y" = 2), time = 5)
	return "[O.alpha],[O.pixel_y]"

// appearance = a mutable appearance.
/proc/t10()
	var/obj/O = mk()
	var/mutable_appearance/M = new(O)
	M.alpha = 50
	M.icon_state = "b"
	animate(O, appearance = M, time = 5)
	return "[O.alpha],[O.icon_state]"

// A non-object target.
/proc/t11()
	try
		animate("not an object", time = 1)
	catch (var/e)
		return err(e)
	return "none"

// A datum target.
/proc/t12()
	var/datum/plain/D = new
	try
		animate(D, alpha = 1, time = 1)
	catch (var/e)
		return err(e)
	return "none"

// Discrete vars.
/proc/t13()
	var/obj/O = mk()
	animate(O, icon_state = "z", dir = WEST, maptext = "hi", time = 5)
	return "[O.icon_state],[O.dir],[O.maptext]"

// Color.
/proc/t14()
	var/obj/O = mk()
	animate(O, color = "#ff0000", time = 5)
	return "[O.color]"

// t15 and t16 (color matrix normalising, numeric coercion) belong to the plain var
// write, which animate() goes through; they are Known gaps there, not animate's.

// A var that is not an appearance var, alone.
/proc/t17()
	var/obj/O = mk()
	O.density = 1
	try
		animate(O, density = 0, time = 5)
	catch (var/e)
		return err(e)
	return "[O.density]"

// A var that is not an appearance var, with another var.
/proc/t18()
	var/obj/O = mk()
	O.density = 1
	try
		animate(O, density = 0, alpha = 3, time = 5)
	catch (var/e)
		return err(e)
	return "[O.density],[O.alpha]"

// An unknown var.
/proc/t19()
	var/obj/O = mk()
	try
		animate(O, nonsense = 0, time = 5)
	catch (var/e)
		return err(e)
	return "[O.alpha]"

// Positional time, loop, easing, flags.
/proc/t20()
	var/obj/O = mk()
	O.pixel_x = 2
	animate(O, pixel_x = 3, 5, 1, LINEAR_EASING, ANIMATION_RELATIVE)
	return "[O.pixel_x]"

/proc/helper_chain()
	animate(alpha = 77, time = 2)

// The previous object is remembered across procs.
/proc/t21()
	var/obj/O = mk()
	animate(O, alpha = 60, time = 5)
	helper_chain()
	return "[O.alpha]"

// An image.
/proc/t22()
	var/image/I = image('icon.dmi', "a")
	animate(I, alpha = 5, pixel_x = 9, time = 5)
	return "[I.alpha],[I.pixel_x]"

// A tagged parallel sequence and END_NOW.
/proc/t23()
	var/obj/O = mk()
	animate(O, pixel_y = 8, time = 10, loop = -1, tag = "bob")
	animate(O, alpha = 12, time = 3, flags = ANIMATION_PARALLEL)
	animate(O, alpha = 13, time = 3, flags = ANIMATION_END_NOW)
	animate(O, tag = "bob")
	return "[O.pixel_y],[O.alpha]"

// A relative color.
/proc/t24()
	var/obj/O = mk()
	O.color = "#808080"
	animate(O, color = "#ff0000", time = 5, flags = ANIMATION_RELATIVE)
	var/c = O.color
	return islist(c) ? jointext(c, ",") : "[c]"

// A relative var on a null-valued var.
/proc/t25()
	var/obj/O = mk()
	O.maptext_width = 20
	animate(O, maptext_x = 4, maptext_width = 10, time = 5, flags = ANIMATION_RELATIVE)
	return "[O.maptext_x],[O.maptext_width]"

// Relative transform with no transform set.
/proc/t26()
	var/obj/O = mk()
	animate(O, transform = matrix(2, 0, 1, 0, 3, 1), time = 5, flags = ANIMATION_RELATIVE)
	return tr(O.transform)

// No object and no earlier animate in a fresh world call: the previous one carries over.
/proc/t27()
	var/obj/O = mk()
	animate(O, alpha = 1, time = 1)
	var/obj/P = mk()
	animate(P, alpha = 2, time = 1)
	animate(alpha = 3, time = 1)
	return "[O.alpha],[P.alpha]"

// A deleted previous object.
/proc/t28()
	var/obj/O = mk()
	animate(O, alpha = 1, time = 1)
	del O
	try
		animate(alpha = 3, time = 1)
	catch (var/e)
		return err(e)
	return "ok"

// The filters var.
/proc/t29()
	var/obj/O = mk()
	O.filters += filter(type = "blur", size = 1)
	animate(O.filters[1], size = 5, time = 10)
	var/dm_filter/F = O.filters[1]
	return "[F.size]"

// A turf.
/proc/t30()
	var/turf/T = locate(2,2,1)
	animate(T, alpha = 99, time = 3)
	return "[T.alpha]"

// A mob.
/proc/t31()
	var/mob/M = new(locate(1,2,1))
	animate(M, pixel_z = 6, alpha = 7, time = 3)
	return "[M.pixel_z],[M.alpha]"

// RELATIVE with a non-number value on a numeric var.
/proc/t32()
	var/obj/O = mk()
	O.alpha = 100
	try
		animate(O, alpha = "x", time = 5, flags = ANIMATION_RELATIVE)
	catch (var/e)
		return err(e)
	return "[O.alpha]"

// flick on several atom kinds returns null and changes nothing.
/proc/t33()
	var/obj/O = mk()
	flick("b", O)
	var/turf/T = locate(3,3,1)
	flick("b", T)
	var/image/I = image('icon.dmi', "a")
	flick("b", I)
	return "[O.icon_state],[T.icon_state],[I.icon_state]"

// The appearance var named, not a mutable appearance: an atom.
/proc/t34()
	var/obj/O = mk()
	var/obj/P = mk()
	P.alpha = 44
	P.pixel_x = 3
	animate(O, appearance = P.appearance, time = 5)
	return "[O.alpha],[O.pixel_x]"

// Which names the list form accepts.
/proc/t35()
	var/list/names = list("plane", "blend_mode", "name", "appearance_flags", "mouse_opacity", "opacity", "render_target", "render_source", "screen_loc", "overlays", "underlays", "invisibility", "infra_luminosity", "suffix", "glide_size", "icon", "text", "desc", "gender", "filters", "vis_flags", "maptext_y", "maptext_height", "pixel_w", "luminosity", "space", "icon_w", "icon_z", "dir", "density", "verbs", "color", "transform")
	var/list/out = list()
	for (var/n in names)
		var/obj/O = mk()
		try
			animate(O, list("[n]" = 1), time = 1)
			out += "[n]=ok"
		catch (var/e)
			out += "[n]=[err(e)]"
	return jointext(out, " ")

// The same names as named arguments, one at a time.
/proc/t36()
	var/obj/O = mk()
	var/list/out = list()
	try
		animate(O, plane = 3, time = 1)
		out += "plane=[O.plane]"
	catch (var/e1)
		out += "plane=[err(e1)]"
	try
		animate(O, name = "zz", time = 1)
		out += "name=[O.name]"
	catch (var/e2)
		out += "name=[err(e2)]"
	try
		animate(O, blend_mode = 2, time = 1)
		out += "blend=[O.blend_mode]"
	catch (var/e3)
		out += "blend=[err(e3)]"
	try
		animate(O, invisibility = 5, suffix = "q", glide_size = 3, infra_luminosity = 2, luminosity = 1, time = 1)
		out += "inv=[O.invisibility],[O.suffix],[O.glide_size],[O.infra_luminosity],[O.luminosity]"
	catch (var/e4)
		out += "inv=[err(e4)]"
	try
		animate(O, alpha = 9, density = 0, time = 1)
	catch (var/e5)
		out += "partial=[O.alpha]"
	return jointext(out, " ")

// animate() with no object and nothing animated yet in this world is checked in t28.
// A null Object.
/proc/t37()
	try
		animate(null, alpha = 3, time = 1)
	catch (var/e)
		return err(e)
	return "ok"

// The client var color: no client headless, so animate a mob's appearance through tag only.
/proc/t38()
	var/obj/O = mk()
	animate(O, alpha = 3, time = 4, loop = -1, easing = SINE_EASING | EASE_IN, flags = ANIMATION_PARALLEL | ANIMATION_LINEAR_TRANSFORM, delay = 2, tag = "t", command = ".x")
	animate(alpha = 8, time = 2)
	return "[O.alpha]"

// The list form plus named vars.
/proc/t39()
	var/obj/O = mk()
	animate(O, list("alpha" = 40), pixel_x = 6, time = 5)
	return "[O.alpha],[O.pixel_x]"

// ANIMATION_SLICE on an animated object: DD's slice branch writes no vars.
/proc/t40()
	var/obj/O = mk()
	animate(O, alpha = 50, time = 5)
	var/r = animate(O, alpha = 0, pixel_x = 3, time = 5, delay = 2, flags = ANIMATION_SLICE)
	return "[O.alpha],[O.pixel_x]|[isnull(r)]"

// ANIMATION_SLICE on an object with no animation.
/proc/t41()
	var/obj/O = mk()
	try
		animate(O, alpha = 0, time = 5, delay = 1, flags = ANIMATION_SLICE)
	catch (var/e)
		return err(e)
	return "[O.alpha]"

// Chaining after a filter target continues the filter, not its owner (TG sm_delam).
/proc/t42()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	animate(O.filters[1], offset = 10, time = 10)
	animate(offset = 0, time = 10)
	var/dm_filter/F = O.filters[1]
	return "[F.offset]"

// A later explicit atom target takes over the chain.
/proc/t43()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	animate(O.filters[1], offset = 5, time = 10)
	try
		animate(O, alpha = 20, time = 10)
		animate(offset = 0, time = 10)
	catch (var/e)
		return err(e)
	var/dm_filter/F = O.filters[1]
	. = "[F.offset]|[O.alpha]"

// The last target stays the filter even after the atom's list is replaced.
/proc/t44()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/dm_filter/F = O.filters[1]
	animate(F, offset = 10, time = 10)
	try
		O.filters = null
		animate(offset = 0, time = 10)
	catch (var/e)
		return err(e)
	. = "[F.offset]"

// animate(null) preserves the last target rather than recording one.
/proc/t45()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/dm_filter/F = O.filters[1]
	animate(F, offset = 5, time = 10)
	animate(null)
	animate(offset = 0, time = 10)
	. = "[F.offset]"

// Stopping the filter target with animate(F) preserves the chain.
/proc/t46()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/dm_filter/F = O.filters[1]
	animate(F, offset = 5, time = 10)
	animate(F)
	try
		animate(offset = 0, time = 10)
	catch (var/e)
		return err(e)
	. = "[F.offset]"

// Stopping a different atom takes over the chain.
/proc/t47()
	var/obj/O = mk()
	var/obj/P = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/dm_filter/F = O.filters[1]
	animate(F, offset = 5, time = 10)
	animate(P)
	try
		animate(offset = 0, time = 10)
	catch (var/e)
		return err(e)
	. = "[F.offset]|[P.alpha]"

// A filter read from a copied list still animates its owner's live filter.
/proc/t48()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/list/L = O.filters.Copy()
	var/dm_filter/F = L[1]
	animate(F, offset = 5, time = 10)
	animate(offset = 0, time = 10)
	. = "[F.offset]|[O.filters[1].offset]"

// Named lookup after duplicate-name += chooses the newest shared filter.
/proc/t49()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "ray")
	O.filters += filter(type = "rays", size = 2, offset = 5, name = "ray")
	animate(O.filters["ray"], offset = 7, time = 10)
	. = "[O.filters[1].offset]|[O.filters[2].offset]|[O.filters["ray"].offset]"

// Renaming the animated filter does not lose the target.
/proc/t50()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/dm_filter/F = O.filters[1]
	animate(F, offset = 5, time = 10)
	F.vars["name"] = "new"
	animate(offset = 0, time = 10)
	. = "[F.offset]"

// Removing the animated filter detaches it from the chain.
/proc/t51()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0)
	var/dm_filter/F = O.filters[1]
	animate(F, offset = 5, time = 10)
	O.filters -= F
	try
		animate(offset = 0, time = 10)
	catch (var/e)
		return err(e)
	. = "[F.offset]"

// Chaining continues the specific filter last animated, not a sibling.
/proc/t52()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "a")
	O.filters += filter(type = "rays", size = 2, offset = 0, name = "b")
	animate(O.filters["a"], offset = 5, time = 10)
	animate(offset = 0, time = 10)
	. = "[O.filters["a"].offset]|[O.filters["b"].offset]"

// Duplicate-name +=: animating a positional proxy, slot 1.
/proc/t53()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "ray")
	O.filters += filter(type = "rays", size = 2, offset = 5, name = "ray")
	animate(O.filters[1], offset = 7, time = 10)
	. = "[O.filters[1].offset]|[O.filters[2].offset]"

// Duplicate-name +=: animating a positional proxy, slot 2.
/proc/t54()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "ray")
	O.filters += filter(type = "rays", size = 2, offset = 5, name = "ray")
	animate(O.filters[2], offset = 7, time = 10)
	. = "[O.filters[1].offset]|[O.filters[2].offset]"

// Duplicate-name +=: holding the named proxy in a local before animate().
/proc/t55()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "ray")
	O.filters += filter(type = "rays", size = 2, offset = 5, name = "ray")
	var/dm_filter/F = O.filters["ray"]
	try
		animate(F, offset = 7, time = 10)
	catch (var/e)
		return err(e)
	. = "[F.offset]|[O.filters[1].offset]"

// A single named lookup is a valid animate target.
/proc/t56()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "ray")
	try
		animate(O.filters["ray"], offset = 7, time = 10)
	catch (var/e)
		return err(e)
	. = "[O.filters["ray"].offset]"

// After removing the duplicate, the remaining named lookup is valid again.
/proc/t57()
	var/obj/O = mk()
	O.filters += filter(type = "rays", size = 1, offset = 0, name = "ray")
	O.filters += filter(type = "rays", size = 2, offset = 5, name = "ray")
	O.filters -= "ray"
	try
		animate(O.filters["ray"], offset = 7, time = 10)
	catch (var/e)
		return err(e)
	. = "[length(O.filters)]|[O.filters[1].offset]"

// Animating a filter whose owner was deleted fails like an unknown filter var.
/proc/t58()
	var/obj/O = mk()
	O.filters += filter(type = "blur", size = 1)
	var/dm_filter/F = O.filters[1]
	animate(F, size = 5, time = 10)
	del O
	var/obj/P = mk()
	P.alpha = 100
	try
		animate(F, size = 2, time = 10)
	catch (var/e)
		return err(e)
	. = "[P.alpha]|[F.size]"

// An omitted positional (TG's `time = 5, , easing = ...`) is coerced to 0 and
// fills the loop slot; it is not an error.
/proc/t59()
	var/obj/O = mk()
	try
		animate(O, alpha = 3, time = 4, , easing = LINEAR_EASING)
	catch (var/e)
		return err(e)
	. = "[O.alpha]"
