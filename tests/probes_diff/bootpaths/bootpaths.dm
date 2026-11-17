/area
	var/area_has_base_lighting

/area/boot_lighting
	area_has_base_lighting = 7

/turf/boot_old

/turf/boot_replacement
	var/light_seen

/turf/boot_replacement/New()
	var/area/our_area = loc
	light_seen = our_area.area_has_base_lighting

/proc/replacement_area()
	var/turf/old = locate(1, 1, 1)
	var/obj/occupant = new(old)
	var/turf/boot_replacement/replacement = new(old)
	return "[replacement.light_seen]|[istype(replacement.loc, /area/boot_lighting)]|[locate(1, 1, 1) == replacement]|[old == replacement]|[occupant.loc == replacement]|[replacement.x]"

/datum/boot_target
	var/listen_lookup = 4

/datum/boot_element/proc/Attach(datum/boot_target/target)
	return target.listen_lookup

/datum/boot_element/venue/Attach(datum/boot_target/target, price)
	return ..() * 10 + price

/proc/element_arguments()
	var/datum/boot_element/element = new /datum/boot_element/venue
	var/list/arguments = list(/datum/boot_element/venue, 5)
	arguments[1] = new /datum/boot_target
	return element.Attach(arglist(arguments))

/datum/boot_port
	var/order

/datum/boot_port/New(order)
	src.order = order

/proc/boot_compare(datum/boot_port/a, datum/boot_port/b)
	return a.order - b.order

/proc/port_sort_arguments()
	var/list/ports = list(new /datum/boot_port(21), new /datum/boot_port(12), new /datum/boot_port(7))
	var/cmp = /proc/boot_compare
	var/start = 2
	for(start in start to ports.len)
		var/pivot = ports[start]
		var/left = 1
		var/right = start
		while(left < right)
			var/mid = (left + right) >> 1
			if(call(cmp)(ports[mid], pivot) > 0)
				right = mid
			else
				left = mid + 1
		if(start != left)
			ports.Insert(left, null)
			ports.Swap(start + 1, left)
			ports.Cut(start + 1, start + 2)
	var/datum/boot_port/first = ports[1]
	var/datum/boot_port/second = ports[2]
	var/datum/boot_port/third = ports[3]
	return "[first.order]|[second.order]|[third.order]"

/obj/boot_recipe_result

/datum/boot_stack_recipe
	var/result_type

/datum/boot_stack_recipe/New(title, result_type, req_amount = 1)
	src.result_type = result_type

/datum/boot_stack_recipe/radial/New(title, result_type, req_amount = 1, category)
	return ..()

/proc/stack_recipe_arguments()
	var/list/recipes = list(new /datum/boot_stack_recipe("base", /obj/boot_recipe_result), new /datum/boot_stack_recipe/radial("child", /obj/boot_recipe_result, category = "category"))
	var/success = 0
	for(var/datum/boot_stack_recipe/recipe in recipes)
		if(recipe && recipe.result_type == /obj/boot_recipe_result)
			success++
	return success

/datum/boot_material
	var/item_sound_override = 6
	var/texture_layer_icon_state = 7

/datum/boot_material/iron

/proc/material_type_predicates()
	var/datum/boot_material/key = /datum/boot_material/iron
	return "[istype(key)]|[istype(key, /datum/boot_material)]|[ispath(key, /datum/boot_material)]"

/proc/material_effect_arguments()
	var/datum/boot_material/material = new /datum/boot_material/iron
	var/list/materials = list()
	materials[material] = list(20, 1)
	var/datum/boot_material/main = materials[1]
	if(!main)
		return "missing main"
	var/list/details = materials[main]
	return "[main.item_sound_override]|[main.texture_layer_icon_state]|[details[1]]"

/proc/sort_empty_range()
	var/start = 4
	var/hi = 4
	var/seen = 0
	for(start in start to hi - 1)
		seen = seen * 10 + start
	return "[seen]|[start]"

/proc/greyscale_list_copy()
	var/list/data = json_decode("{\"blend_mode\":\"overlay\",\"icon_state\":\"walk\"}")
	var/list/copied = data.Copy()
	copied["icon_state"] = "run"
	return "[copied.len]|[copied["blend_mode"]]|[data["icon_state"]]|[copied["icon_state"]]"

/proc/mixed_list_copy()
	var/list/data = list("lead", "first" = 11, "keep", "last" = 55)
	var/list/copied = data.Copy(2, 4)
	return "[copied.len]|[copied[1]]|[copied["first"]]|[copied[2]]|[isnull(copied["last"])]"

/proc/generated_sprite_name()
	var/prefix = "café"
	var/index = 83
	var/sprite_name = "[prefix]_[index]"
	return "[istext(sprite_name)]|[length(sprite_name)]|[length_char(sprite_name)]"

/proc/greyscale_numeric_value()
	var/list/values = json_decode("\[42,\"17\",\"#ff0000\"\]")
	return "[text2num(values[1])]|[text2num(values[2])]|[isnull(text2num(values[3]))]"

/world/New()
	text2file("replacement_area=[replacement_area()]\n", "oracle_bootpaths.txt")
	text2file("element_arguments=[element_arguments()]\n", "oracle_bootpaths.txt")
	text2file("port_sort_arguments=[port_sort_arguments()]\n", "oracle_bootpaths.txt")
	text2file("stack_recipe_arguments=[stack_recipe_arguments()]\n", "oracle_bootpaths.txt")
	text2file("material_type_predicates=[material_type_predicates()]\n", "oracle_bootpaths.txt")
	text2file("material_effect_arguments=[material_effect_arguments()]\n", "oracle_bootpaths.txt")
	text2file("sort_empty_range=[sort_empty_range()]\n", "oracle_bootpaths.txt")
	text2file("greyscale_list_copy=[greyscale_list_copy()]\n", "oracle_bootpaths.txt")
	text2file("mixed_list_copy=[mixed_list_copy()]\n", "oracle_bootpaths.txt")
	text2file("generated_sprite_name=[generated_sprite_name()]\n", "oracle_bootpaths.txt")
	text2file("greyscale_numeric_value=[greyscale_numeric_value()]\n", "oracle_bootpaths.txt")
