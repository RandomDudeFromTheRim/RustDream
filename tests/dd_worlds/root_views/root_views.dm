var/global/deleted = 0
var/global/query_database_ref
/datum/subject
    var/value = 17
    Del()
        deleted++
        return ..()

/proc/check_view()
    var/datum/subject/subject = new
    var/list/view = subject.vars
    subject = null
    var/datum/force = new
    refcount(force)
    var/held = deleted == 0
    var/readable = 0
    try
        readable = view["value"] == 17
    catch
        readable = -1
    view = null
    refcount(force)
    return "vars held=[held] readable=[readable]"

/world/New()
    var/result = check_view()
    var/datum/force = new
    refcount(force)
    text2file("[result] released=[deleted == 1]", "log.txt")
    check_query()
    check_counts()
    check_explicit()
    check_del_view()
    text2file("ok", "done.txt")

/proc/check_counts()
    var/datum/subject/subject = new
    var/a = refcount(subject)
    var/list/view = subject.vars
    var/b = refcount(subject)
    var/c = refcount(view)
    var/list/holder = list(view)
    var/d = refcount(subject)
    view = null
    var/e = refcount(subject)
    holder = null
    var/f = refcount(subject)
    text2file("counts=[a],[b],[c],[d],[e],[f]", "log.txt")

/proc/check_explicit()
    var/datum/subject/subject = new
    var/list/view = subject.vars
    del(subject)
    text2file("explicit null=[isnull(view)] len=[length(view)]", "log.txt")

/proc/check_del_view()
    var/datum/subject/subject = new
    var/list/view = subject.vars
    var/error = "none"
    try
        del(view)
    catch(var/exception/e)
        error = e.name
    text2file("delview objectnull=[isnull(subject)] viewnull=[isnull(view)] error=[error]", "log.txt")

/proc/check_query()
    fdel("query-root.db")
    var/database/query/query = build_query()
    var/datum/force = new
    refcount(force)
    var/row = query.NextRow()
    var/value = query.GetColumn(1)
    text2file("query row=[row] value=[value]", "log.txt")
    text2file("query wrapper_alive=[!isnull(locate(query_database_ref))]", "log.txt")
    del(query)
    fdel("query-root.db")

/proc/build_query()
    var/database/connection = new("query-root.db")
    query_database_ref = "\ref[connection]"
    var/database/query/query = new("SELECT 17")
    query.Execute(connection)
    connection = null
    return query
