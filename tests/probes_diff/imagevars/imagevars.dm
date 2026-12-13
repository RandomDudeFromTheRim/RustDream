// image vars: new /image args, override, loc writes, deleted images
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "imagevars probe"
	tick_lag = 1

/obj/holder
/obj/holder/tilted
	transform = matrix(2, 0, 0, 3, 4, 5)
/image/custom
	icon_state = "custom"

/proc/shape(image/I, atom/holder)
	return "[I.icon == 'grid.png']|[I.loc == holder]|[I.icon_state]|[I.layer]|[I.dir]|[I.pixel_x]|[I.pixel_y]"

// `new /image(...)` takes the same arguments as image().
/proc/t1()
	var/obj/holder/H = new
	var/image/I = new('grid.png', H, "s", 5, NORTH, 3, 4)
	return shape(I, H)

/proc/t2()
	var/image/I = new /image('grid.png', "s")
	return shape(I, null)

// override starts false and reads back what was written.
/proc/t3()
	var/image/I = image('grid.png')
	var/before = "[I.override]"
	I.override = 1
	return "[before]|[I.override]|[isnull(I.loc)]"

// image.loc is a plain var: it follows writes and never enters contents.
/proc/t4()
	var/obj/holder/A = new
	var/obj/holder/B = new
	var/image/I = image('grid.png', A)
	I.loc = B
	return "[I.loc == B]|[A.contents.len]|[B.contents.len]"

// A deleted image reads as null through every reference, lists included.
/proc/t5()
	var/image/I = image('grid.png')
	var/list/L = list(I)
	del(I)
	return "[isnull(I)]|[L.len]|[isnull(L[1])]"

// Subtype defaults survive new() with positional args.
/proc/t6()
	var/image/custom/I = new('grid.png')
	return "[I.icon_state]|[I.type]|[istype(I, /image)]"

// An image is not an atom: no x/y/z and no contents.
/proc/t7()
	var/obj/holder/H = new
	var/image/I = image('grid.png', H)
	return "[isloc(I)]|[ismovable(I)]|[istype(I, /atom)]"

// Deleting the obj an image sits on clears the image's loc.
/proc/t8()
	var/obj/holder/H = new
	var/image/I = image('grid.png', H)
	del(H)
	return "[isnull(I.loc)]"

// A mutable appearance has an override var as well, starting false.
/proc/t9()
	var/mutable_appearance/M = new
	var/before = "[M.override]"
	M.override = 1
	return "[before]|[M.override]"

// ..() from an /image New takes the args it is given, named ones bound first.
/image/named/New(icon, loc, icon_state, layer)
	..()

/proc/t10()
	var/image/named/I = new('grid.png', icon_state = "n", layer = 7)
	return "[I.icon_state]|[I.layer]|[isnull(I.loc)]"

// image(icon = atom) copies the atom's appearance, including its transform.
/proc/t11()
	var/obj/holder/H = new
	var/image/I = image(icon = H)
	return "[isnull(I.transform)]|[I.transform.a]|[I.transform.d]"

/proc/t12()
	var/obj/holder/H = new
	H.transform = matrix(2, 0, 0, 3, 4, 5)
	var/image/I = image(icon = H)
	return "[I.transform.a]|[I.transform.d]|[I.transform.e]|[I.transform.f]"

// A default transform read back from an appearance is a matrix, not null.
/proc/t13()
	var/obj/holder/H = new
	var/mutable_appearance/A = H.appearance
	return "[isnull(A.transform)]|[A.transform.a]|[A.transform.d]"

// Copying an appearance into a mutable appearance restores the same matrix.
/proc/t14()
	var/obj/holder/H = new
	var/mutable_appearance/M = new(H.appearance)
	return "[isnull(M.transform)]|[M.transform.a]|[M.transform.d]"

// A six-element list assigned to transform reads back as a matrix.
/proc/t15()
	var/obj/holder/H = new
	H.transform = list(2, 0, 0, 3, 4, 5)
	var/image/I = image(icon = H)
	return "[isnull(I.transform)]|[I.transform.a]|[I.transform.d]|[I.transform.e]|[I.transform.f]"

// Assigning null restores the default identity transform on read.
/proc/t16()
	var/obj/holder/H = new
	H.transform = matrix(2, 0, 0, 3, 4, 5)
	H.transform = null
	var/image/I = image(icon = H)
	return "[isnull(I.transform)]|[I.transform.a]|[I.transform.d]"

// A compiled class transform is copied into the image as a matrix.
/proc/t17()
	var/obj/holder/tilted/H = new
	var/image/I = image(icon = H)
	return "[I.transform.a]|[I.transform.d]|[I.transform.e]|[I.transform.f]"

// A mutable appearance's opacity is a real appearance var (TG's jerrycan highlight).
/proc/t18()
	var/mutable_appearance/M = new
	var/before = "[M.opacity]"
	M.opacity = 1
	return "[before]|[M.opacity]"

// An image's opacity, for the image-family branch of the same var write.
/proc/t19()
	var/image/I = image('grid.png')
	var/before = "[I.opacity]"
	I.opacity = 1
	return "[before]|[I.opacity]"

/obj/image_prototype
	icon = 'grid.png'
	icon_state = "prototype"
	layer = 6
	dir = WEST
	pixel_x = 3
	alpha = 128

/mob/image_prototype
	icon = 'grid.png'
	icon_state = "mob"
	dir = EAST

/proc/t20()
	var/image/I = image(/obj/image_prototype)
	return "[shape(I, null)]|[I.alpha]"

/proc/t21()
	var/obj/holder/H = new
	var/image/custom/I = new(/obj/image_prototype, H, icon_state = "override", dir = NORTH)
	return "[shape(I, H)]|[I.alpha]"

/proc/t22()
	var/image/I = image(/mob/image_prototype)
	return "[I.icon == 'grid.png']|[I.icon_state]|[I.dir]"
