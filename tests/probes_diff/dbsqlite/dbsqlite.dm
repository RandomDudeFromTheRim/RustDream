// /database and /database/query (built-in SQLite) against dd.exe.
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// Every check opens its own database file and deletes it again.

/world
	name = "dbsqlite probe"
	tick_lag = 1

/proc/shape(v)
	if(isnull(v)) return "null"
	if(isnum(v)) return "num:[v]"
	if(istext(v)) return "text:[v]"
	if(islist(v))
		var/list/L = v
		var/out = "list([L.len]):"
		for(var/k in L)
			out += "[shape(k)]"
			if(!isnum(k) && L[k] != null) out += "=[shape(L[k])]"
			out += ","
		return out
	if(isfile(v)) return "file:[v]"
	return "other:[v]"

/proc/fresh(name)
	fdel(name)
	return new /database(name)

/proc/dbrun(database/db, sql)
	var/database/query/q = new(sql)
	q.Execute(db)
	return q

// Basic round trip with parameters, GetRowData, GetColumn, Columns.
/proc/t1()
	var/database/db = fresh("tmp/p1.db")
	dbrun(db, "CREATE TABLE t (id int, name string, points float)")
	var/database/query/q = new("INSERT INTO t VALUES (?, ?, ?)", 1, "foo", 1.5)
	var/r = q.Execute(db)
	var/out = "exec=[shape(r)] ra=[shape(q.RowsAffected())] err=[shape(q.Error())]"
	q.Add("SELECT * FROM t WHERE id = ?", 1)
	out += " exec2=[shape(q.Execute(db))]"
	out += " next=[shape(q.NextRow())]"
	out += " row=[shape(q.GetRowData())]"
	out += " c0=[shape(q.GetColumn(0))] c1=[shape(q.GetColumn(1))] c2=[shape(q.GetColumn(2))] c3=[shape(q.GetColumn(3))] c4=[shape(q.GetColumn(4))]"
	out += " cols=[shape(q.Columns())] k0=[shape(q.Columns(0))] k1=[shape(q.Columns(1))] k3=[shape(q.Columns(3))] k10=[shape(q.Columns(10))]"
	out += " kname=[shape(q.Columns("name"))]"
	out += " err=[shape(q.Error())] msg=[shape(q.ErrorMsg())]"
	out += " next2=[shape(q.NextRow())] after=[shape(q.GetColumn(1))] row2=[shape(q.GetRowData())]"
	del q
	del db
	fdel("tmp/p1.db")
	return out

// Value conversions out of SQLite.
/proc/t2()
	var/database/db = fresh("tmp/p2.db")
	var/database/query/q = dbrun(db, "SELECT 1, 2.5, 'txt', NULL, x'414243', 16777217, 9007199254740993, -0.0, '12', 1e40, CAST('3abc' AS INTEGER), ''")
	var/out = "next=[shape(q.NextRow())]"
	for(var/i in 0 to 12)
		out += " [i]=[shape(q.GetColumn(i))]"
	out += " cols=[shape(q.Columns())]"
	del q
	del db
	fdel("tmp/p2.db")
	return out

// Parameter conversions into SQLite.
/proc/t3()
	var/database/db = fresh("tmp/p3.db")
	var/database/query/q = new("SELECT typeof(?), typeof(?), typeof(?), typeof(?), typeof(?), typeof(?), ?, ?, ?", 1, 1.5, "s", null, list(1,2), /datum, 3, 0.1, 16777216)
	q.Execute(db)
	var/out = "err=[shape(q.Error())] msg=[shape(q.ErrorMsg())] next=[shape(q.NextRow())] row=[shape(q.GetRowData())]"
	del q
	del db
	fdel("tmp/p3.db")
	return out

// Syntax errors set the query's and the database's error.
/proc/t4()
	var/database/db = fresh("tmp/p4.db")
	var/database/query/q = new("I am the greatest SQL query writer of all time.")
	var/r = q.Execute(db)
	var/out = "exec=[shape(r)] qe=[shape(q.Error())] qm=[shape(q.ErrorMsg())] de=[shape(db.Error())] dm=[shape(db.ErrorMsg())]"
	q.Add("SELECT 1")
	r = q.Execute(db)
	out += " exec2=[shape(r)] qe2=[shape(q.Error())] qm2=[shape(q.ErrorMsg())] de2=[shape(db.Error())] dm2=[shape(db.ErrorMsg())]"
	dbrun(db, "SELECT * FROM missing_table")
	out += " de3=[shape(db.Error())] dm3=[shape(db.ErrorMsg())]"
	del q
	del db
	fdel("tmp/p4.db")
	return out

// Execute with no open database is a runtime error.
/proc/t5()
	var/database/db = new()
	var/database/query/q = new("CREATE TABLE foobar (id int)")
	try
		q.Execute(db)
	catch(var/exception/e)
		return "caught:[e.name]"
	return "no error"

/proc/t6()
	var/database/query/q = new("SELECT 1")
	try
		var/r = q.Execute()
		return "no error:[shape(r)]"
	catch(var/exception/e)
		return "caught:[e.name]"

// Execute(filename) opens a new database for the query.
/proc/t7()
	fdel("tmp/p7.db")
	var/database/query/q = new("CREATE TABLE z (a)")
	q.Execute("tmp/p7.db")
	var/out = "db=[shape(istype(q.database, /database))] err=[shape(q.Error())] exists=[shape(fexists("tmp/p7.db"))]"
	del q
	fdel("tmp/p7.db")
	return out

// Clear, empty Add, Execute without a command.
/proc/t8()
	var/database/db = fresh("tmp/p8.db")
	var/database/query/q = new("invalid command text")
	q.Clear()
	q.Add()
	var/r = q.Execute(db)
	var/out = "exec=[shape(r)] err=[shape(q.Error())] msg=[shape(q.ErrorMsg())] next=[shape(q.NextRow())] row=[shape(q.GetRowData())] cols=[shape(q.Columns())]"
	del q
	del db
	fdel("tmp/p8.db")
	return out

// NextRow past the end, GetRowData with no row, Reset rewinds.
/proc/t9()
	var/database/db = fresh("tmp/p9.db")
	dbrun(db, "CREATE TABLE t (v int)")
	dbrun(db, "INSERT INTO t VALUES (1), (2), (3)")
	var/database/query/q = dbrun(db, "SELECT v FROM t ORDER BY v")
	var/out = "before=[shape(q.GetColumn(1))] rowb=[shape(q.GetRowData())] eb=[shape(q.Error())]"
	while(q.NextRow())
		out += " v=[shape(q.GetColumn(1))]"
	out += " end=[shape(q.NextRow())] last=[shape(q.GetColumn(1))] rowe=[shape(q.GetRowData())] ee=[shape(q.Error())] me=[shape(q.ErrorMsg())]"
	var/r = q.Reset()
	out += " reset=[shape(r)] after=[shape(q.NextRow())] v=[shape(q.GetColumn(1))]"
	out += " ra=[shape(q.RowsAffected())]"
	var/c = q.Close()
	out += " close=[shape(c)] next=[shape(q.NextRow())] v=[shape(q.GetColumn(1))]"
	del q
	del db
	fdel("tmp/p9.db")
	return out

// RowsAffected after insert/update/delete and DDL.
/proc/t10()
	var/database/db = fresh("tmp/p10.db")
	var/database/query/q = dbrun(db, "CREATE TABLE t (v int)")
	var/out = "ddl=[shape(q.RowsAffected())]"
	q.Add("INSERT INTO t VALUES (1), (2), (3)")
	q.Execute(db)
	out += " ins=[shape(q.RowsAffected())]"
	q.Add("UPDATE t SET v = v + 1 WHERE v > 1")
	q.Execute(db)
	out += " upd=[shape(q.RowsAffected())]"
	q.Add("SELECT * FROM t")
	q.Execute(db)
	out += " sel=[shape(q.RowsAffected())]"
	q.NextRow()
	out += " sel1=[shape(q.RowsAffected())]"
	q.Add("DELETE FROM t")
	q.Execute(db)
	out += " del=[shape(q.RowsAffected())]"
	del q
	del db
	fdel("tmp/p10.db")
	return out

// Too many and too few parameters.
/proc/t11()
	var/database/db = fresh("tmp/p11.db")
	var/database/query/q = new("CREATE TABLE test (id int)", 1, "foo", 1.5)
	q.Execute(db)
	var/out = "many=[shape(q.Error())] [shape(q.ErrorMsg())]"
	q.Add("INSERT INTO test VALUES (?, ?, ?)", 1)
	q.Execute(db)
	out += " few=[shape(q.Error())] [shape(q.ErrorMsg())] ra=[shape(q.RowsAffected())]"
	q.Add("SELECT count(*), max(id) FROM test")
	q.Execute(db)
	q.NextRow()
	out += " row=[shape(q.GetRowData())]"
	del q
	del db
	fdel("tmp/p11.db")
	return out

// Open twice and Close. dd.exe crashes on the second close of a /database that a
// query ran on (Close, Open of an open database, or del; tests/dd_worlds/db_second_close),
// so each database object here is closed at most once and never deleted (a garbage
// collected database closes too, so they stay referenced from a global).
var/list/keep_open = list()
/proc/t12()
	fdel("tmp/p12a.db")
	fdel("tmp/p12b.db")
	var/database/db = new("tmp/p12a.db")
	var/database/query/q = new("CREATE TABLE a (v)")
	q.Execute(db)
	var/r = db.Open("tmp/p12b.db")
	var/out = "open=[shape(r)] dbe=[shape(db.Error())] [shape(db.ErrorMsg())]"
	q.Add("SELECT name FROM sqlite_master")
	q.Execute(db)
	out += " next=[shape(q.NextRow())] err=[shape(q.Error())]"
	fdel("tmp/p12e.db")
	var/database/db2 = new("tmp/p12e.db")
	var/c = db2.Close()
	out += " close=[shape(c)] dbe=[shape(db2.Error())] [shape(db2.ErrorMsg())] name=[findtext("[db2]", "p12e.db") > 0]"
	var/database/query/q2 = new("SELECT 1")
	out += " exec-after-close=[shape(q2.Execute(db2))] err=[shape(q2.Error())] [shape(q2.ErrorMsg())] db=[shape(db2.Error())] [shape(db2.ErrorMsg())]"
	db2.Open("tmp/p12e.db")
	q2.Add("CREATE TABLE e (v)")
	q2.Execute(db2)
	q2.Add("SELECT name FROM sqlite_master")
	q2.Execute(db2)
	q2.NextRow()
	out += " a=[shape(q2.GetColumn(1))]"
	var/database/db3 = new("tmp/p12c.db")
	db3.Open("tmp/p12d.db")
	db3.Close()
	db3.Close()
	out += " unused=[shape(db3.Error())] [shape(db3.ErrorMsg())]"
	del db3
	keep_open += list(db, db2, q, q2)
	return out

// Values stored in a text column, a numeric-affinity column and a blob.
/proc/t13()
	var/database/db = fresh("tmp/p13.db")
	dbrun(db, "CREATE TABLE t (a text, b numeric, c blob, d)")
	var/database/query/q = new("INSERT INTO t VALUES (?, ?, ?, ?)", 5, "7", "x", 2.25)
	q.Execute(db)
	q.Add("SELECT a, b, c, d, typeof(a), typeof(b), typeof(c), typeof(d) FROM t")
	q.Execute(db)
	q.NextRow()
	var/out = "row=[shape(q.GetRowData())]"
	del q
	del db
	fdel("tmp/p13.db")
	return out

// Question marks inside quotes, numbered parameters and multiple statements.
/proc/t14()
	var/database/db = fresh("tmp/p14.db")
	var/database/query/q = new("SELECT '?', ?, \"?\"", 9)
	q.Execute(db)
	var/out = "e1=[shape(q.Error())] [shape(q.ErrorMsg())] n=[shape(q.NextRow())] row=[shape(q.GetRowData())]"
	q.Add("SELECT ?2, ?1", "one", "two")
	q.Execute(db)
	out += " e2=[shape(q.Error())] n=[shape(q.NextRow())] row=[shape(q.GetRowData())]"
	q.Add("CREATE TABLE m (v); INSERT INTO m VALUES (4)")
	q.Execute(db)
	out += " e3=[shape(q.Error())] [shape(q.ErrorMsg())]"
	q.Add("SELECT count(*) FROM m")
	q.Execute(db)
	q.NextRow()
	out += " m=[shape(q.GetColumn(1))] e4=[shape(q.Error())] [shape(q.ErrorMsg())]"
	del q
	del db
	fdel("tmp/p14.db")
	return out

// Add appends or replaces? Add twice then Execute.
/proc/t15()
	var/database/db = fresh("tmp/p15.db")
	var/database/query/q = new("SELECT 1")
	q.Add(" , 2")
	q.Execute(db)
	var/out = "e=[shape(q.Error())] [shape(q.ErrorMsg())] n=[shape(q.NextRow())] row=[shape(q.GetRowData())]"
	q.Add("SELECT ", "3")
	q.Execute(db)
	// dd.exe's SQLite 3.7.12 says near " ": syntax error, a current one "incomplete input".
	out += " e2=[shape(q.Error())] n=[shape(q.NextRow())] row=[shape(q.GetRowData())]"
	del q
	del db
	fdel("tmp/p15.db")
	return out

// Error codes for constraint violations and a missing table, and the error clearing.
/proc/t16()
	var/database/db = fresh("tmp/p16.db")
	dbrun(db, "CREATE TABLE u (v int UNIQUE)")
	dbrun(db, "INSERT INTO u VALUES (1)")
	var/database/query/q = dbrun(db, "INSERT INTO u VALUES (1)")
	// The UNIQUE message changed after SQLite 3.7.12 ("column v is not unique" on dd.exe).
	var/out = "uniq=[shape(q.Error())] db=[shape(db.Error())]"
	q.Add("SELECT * FROM nope")
	q.Execute(db)
	out += " missing=[shape(q.Error())] [shape(q.ErrorMsg())]"
	q.Add("SELECT 1")
	q.Execute(db)
	out += " ok=[shape(q.Error())] [shape(q.ErrorMsg())] db=[shape(db.Error())] [shape(db.ErrorMsg())]"
	del q
	del db
	fdel("tmp/p16.db")
	return out

// A fresh /database and query before anything ran.
/proc/t17()
	var/database/db = new()
	var/database/query/q = new()
	var/out = "dbe=[shape(db.Error())] dbm=[shape(db.ErrorMsg())] qe=[shape(q.Error())] qm=[shape(q.ErrorMsg())] next=[shape(q.NextRow())] ra=[shape(q.RowsAffected())] cols=[shape(q.Columns())] col=[shape(q.GetColumn(1))] row=[shape(q.GetRowData())] reset=[shape(q.Reset())] close=[shape(q.Close())] dbclose=[shape(db.Close())]"
	out += " binobj=[shape(db._binobj)]"
	return out

// Opening a path that cannot be created.
/proc/t18()
	var/database/db = new()
	var/out
	try
		db.Open("tmp/no_such_dir/x/y.db")
		out = "open ok err=[shape(db.Error())] [shape(db.ErrorMsg())]"
	catch(var/exception/e)
		out = "caught:[e.name]"
	return out

// Columns of a statement that returns no rows, before NextRow.
/proc/t19()
	var/database/db = fresh("tmp/p19.db")
	dbrun(db, "CREATE TABLE t (alpha, beta)")
	var/database/query/q = dbrun(db, "SELECT alpha, beta AS b FROM t")
	var/out = "cols=[shape(q.Columns())] c1=[shape(q.Columns(1))] next=[shape(q.NextRow())] cols2=[shape(q.Columns())] e=[shape(q.Error())]"
	del q
	del db
	fdel("tmp/p19.db")
	return out

// Two queries on one database at once.
/proc/t20()
	var/database/db = fresh("tmp/p20.db")
	dbrun(db, "CREATE TABLE t (v)")
	dbrun(db, "INSERT INTO t VALUES (1), (2)")
	var/database/query/a = dbrun(db, "SELECT v FROM t ORDER BY v")
	var/database/query/b = dbrun(db, "SELECT v FROM t ORDER BY v DESC")
	a.NextRow()
	b.NextRow()
	var/out = "a=[shape(a.GetColumn(1))] b=[shape(b.GetColumn(1))]"
	a.NextRow()
	out += " a2=[shape(a.GetColumn(1))]"
	del a
	del b
	del db
	fdel("tmp/p20.db")
	return out

// The vars of the built-in datums.
/proc/t21()
	var/database/db = new()
	var/database/query/q = new("SELECT 1")
	var/out = ""
	for(var/v in db.vars) out += "[v],"
	out += "|"
	for(var/v in q.vars) out += "[v],"
	return out

/proc/names(database/query/q)
	var/list/L = q.Columns()
	if(!L) return "null"
	return jointext(L, "|")

// How Add writes arguments into the query text (column names show the text).
/proc/t22()
	var/database/db = fresh("tmp/p22.db")
	var/database/query/q = new("SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?", 1/3, 123456789, 1e7, 1e30, -0.5, "it's", "a?b", "", 100000, 0.000001)
	q.Execute(db)
	var/out = "a=[names(q)] [q.Error()]"
	q.Add("SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?", 2147483647, 2147483648, 4294967296, 3e9, 1e15, -2147483648, -2147483649, 123456.7, 1e-300 * 1e-300)
	q.Execute(db)
	out += " b=[names(q)] [q.Error()]"
	q.Add("SELECT 1e40 + ?", 1e40)
	q.Execute(db)
	out += " inf=[q.Error()] [q.ErrorMsg()]"
	q.Add("SELECT ?", "a\"b\\c\td")
	q.Execute(db)
	q.NextRow()
	out += " str=[names(q)] v=[q.GetColumn(1)]"
	del q
	del db
	fdel("tmp/p22.db")
	return out

// ? is replaced everywhere, quoted or not, and only by the arguments of the same Add.
/proc/t23()
	var/database/db = fresh("tmp/p23.db")
	var/database/query/q = new("SELECT \"?\", ?", 1, 2)
	q.Execute(db)
	var/out = "dq=[names(q)] [q.Error()]"
	q.Add("SELECT ?, ?", "x?", 5)
	q.Execute(db)
	out += " inparam=[names(q)]"
	q.Add("SELECT ?", 1)
	q.Add(", ?", 2)
	q.Execute(db)
	out += " two=[names(q)]"
	q.Add("SELECT ?, ")
	q.Add("?", 1, 2)
	q.Execute(db)
	out += " cross=[names(q)]"
	q.Add("SELECT 1 AS ", "x")
	q.Add("a, ?", 3)
	q.Execute(db)
	out += " cross2=[names(q)]"
	q.Add("SELECT ?, ?, ?", new/datum, list("a"), /datum)
	q.Execute(db)
	out += " objs=[names(q)]"
	q.Add(list("SELECT ?", 7))
	q.Execute(db)
	out += " listarg=[names(q)]"
	q.Add(5)
	q.Execute(db)
	out += " numarg=[names(q)] [q.Error()] [q.ErrorMsg()]"
	q.Add(null)
	out += " null=[q.Execute(db)] [q.Error()] [names(q)]"
	del q
	del db
	fdel("tmp/p23.db")
	return out

// When Add starts over, re-running Execute, Close and Reset.
/proc/t24()
	var/database/db = fresh("tmp/p24.db")
	var/database/query/q = new("SELECT 1")
	q.Execute(db)
	q.Add("SELECT 2")
	var/out = "pending=[names(q)] next=[q.NextRow()] [isnull(q.GetColumn(1))] text=[q]"
	q.Execute(db)
	out += " ran=[names(q)] next=[q.NextRow()] [q.GetColumn(1)]"
	q.Execute(db)
	out += " rerun=[names(q)] next=[q.NextRow()] [q.GetColumn(1)]"
	q.Close()
	out += " closed next=[q.NextRow()] [isnull(q.GetColumn(1))] [isnull(q.Columns())] [isnull(q.GetRowData())]"
	out += " exec=[q.Execute(db)] next=[q.NextRow()] [q.GetColumn(1)]"
	q.Close()
	q.Add(" , 2")
	out += " close-add=[q.Execute(db)] [q.Error()] [q.ErrorMsg()] [names(q)]"
	q.Add("SELECT 3")
	q.Reset()
	q.Add(", 4")
	out += " reset-add=[q.Execute(db)] [names(q)] text=[q]"
	q.Clear()
	out += " clear next=[q.NextRow()] cols=[names(q)] exec=[q.Execute(db)] [q.Error()] text=[q]"
	del q
	del db
	fdel("tmp/p24.db")
	return out

// RowsAffected reads the connection, Columns out of range, statements after the first.
/proc/t25()
	var/database/db = fresh("tmp/p25.db")
	var/database/query/c = new("CREATE TABLE t (v)")
	c.Execute(db)
	var/database/query/ins = new("INSERT INTO t VALUES (1), (2), (3)")
	ins.Execute(db)
	var/database/query/sel = new("SELECT * FROM t")
	sel.Execute(db)
	var/database/query/one = new("INSERT INTO t VALUES (9)")
	one.Execute(db)
	var/out = "ra ins=[ins.RowsAffected()] sel=[sel.RowsAffected()] one=[one.RowsAffected()]"
	sel.NextRow()
	out += " cols 1=[sel.Columns(1)] 2=[isnull(sel.Columns(2))][istext(sel.Columns(2))] -1=[sel.Columns(-1)]"
	var/database/query/q = new("SELECT 1; SELECT 2")
	q.Execute(db)
	out += " multi=[names(q)] [q.Error()] next=[q.NextRow()] [q.GetColumn(1)] [q.NextRow()]"
	q.Add("SELECT 1;")
	q.Execute(db)
	out += " semi=[names(q)] [q.Error()]"
	q.Add("CREATE TABLE m (v); INSERT INTO m VALUES (4)")
	q.Execute(db)
	q.Add("SELECT count(*) FROM m")
	q.Execute(db)
	q.NextRow()
	out += " m=[q.GetColumn(1)]"
	q.Add("   ")
	out += " ws=[q.Execute(db)] [q.Error()] [q.ErrorMsg()] [names(q)]"
	del c
	del ins
	del sel
	del one
	del q
	del db
	fdel("tmp/p25.db")
	return out

// The database's error outlives Add and clears on the next successful step.
/proc/t26()
	var/database/db = fresh("tmp/p26.db")
	var/database/query/q = new("SELECT * FROM nothere")
	q.Execute(db)
	var/out = "err=[db.Error()] [db.ErrorMsg()]"
	q.Add("SELECT 1")
	out += " after-add=[db.Error()] [db.ErrorMsg()] q=[q.Error()] [q.ErrorMsg()]"
	q.Execute(db)
	out += " after-ok=[db.Error()] [db.ErrorMsg()] q=[q.Error()] [q.ErrorMsg()]"
	q.Add("SELECT abs(-9223372036854775807 - 1)")
	out += " overflow=[q.Execute(db)] [q.Error()] [q.ErrorMsg()] next=[q.NextRow()] db=[db.Error()]"
	q.Add("SELECT x'00ff', 1.0, 2.0e0, 50000, -7")
	q.Execute(db)
	q.NextRow()
	out += " conv=[shape(q.GetRowData())]"
	q.Add("SELECT 1 AS a, 2 AS b, 3 AS a")
	q.Execute(db)
	q.NextRow()
	out += " dup=[shape(q.GetRowData())] cols=[names(q)]"
	del q
	del db
	fdel("tmp/p26.db")
	return out

// Opening odd names, and the text of a database and a query.
/proc/t27()
	var/database/a = new()
	a.Open("")
	var/database/query/q = new("SELECT 3")
	var/out = "empty=[shape(a.ErrorMsg())]"
	try
		q.Execute(a)
		out += " exec ok"
	catch(var/exception/e)
		out += " exec [e.name]"
	var/database/b = new()
	b.Open(5)
	try
		q.Execute(b)
		out += " num ok"
	catch(var/exception/e2)
		out += " num [e2.name]"
	fdel("tmp/p27.db")
	q.Execute("tmp/p27.db")
	var/database/c = q.database
	out += " text=[q.Error()] istype=[istype(c, /database)] name=[copytext("[c]", -10)] full=[findtext("[c]", ":") || findtext("[c]", "/") == 1] q=[q] a=[shape("[a]")]"
	del q
	del c
	fdel("tmp/p27.db")
	return out

// A file that is not a database opens without error; queries that read it fail.
/proc/t28()
	fdel("tmp/p28.txt")
	text2file("this is not a database file at all, just some text that is long enough to have a header", "tmp/p28.txt")
	var/database/db = new("tmp/p28.txt")
	var/out = "open=[db.Error()] [shape(db.ErrorMsg())]"
	// SQLite 3.7.12 runs SELECT 1 on such a file and words the error "file is encrypted
	// or is not a database"; a current SQLite fails the prepare with "file is not a
	// database". Only the code of a statement that reads the file is compared.
	var/database/query/q = new("CREATE TABLE z (v)")
	out += " create=[q.Execute(db)] [q.Error()] db=[db.Error()]"
	del q
	del db
	fdel("tmp/p28.txt")
	return out

// Deleting the database ends its queries' rows; Open creates missing folders.
/proc/t29()
	fdel("tmp/p29.db")
	var/database/db = new("tmp/p29.db")
	var/database/query/x = new("SELECT 1")
	x.Execute(db)
	var/out = "same=[x.database == db]"
	del db
	out += " deleted next=[x.NextRow()] [isnull(x.GetColumn(1))]"
	del x
	fdel("tmp/p29.db")
	fdel("tmp/p29dir/")
	var/database/d = new("tmp/p29dir/sub/x.db")
	out += " dir=[fexists("tmp/p29dir/sub/x.db")] [d.Error()]"
	del d
	fdel("tmp/p29dir/")
	return out

/proc/codes(t)
	if(!istext(t)) return shape(t)
	var/out = ""
	for(var/i in 1 to length(t))
		out += "[text2ascii(t, i)],"
	return out

// Opening a folder as the database file: Open fails and keeps no connection, so queries
// on it see a closed database. (The folder comes from an Open of a file inside it.)
/proc/t30()
	fdel("tmp/p30dir/")
	var/database/maker = new("tmp/p30dir/inner.db")
	del maker
	var/database/db = new()
	db.Open("tmp/p30dir")
	var/out = "dir=[fexists("tmp/p30dir/inner.db")] open=[db.Error()] [shape(db.ErrorMsg())] text=[length("[db]") > 0]"
	var/database/query/q = new("SELECT 1")
	try
		out += " exec=[q.Execute(db)] [q.Error()] [shape(q.ErrorMsg())] db=[db.Error()] next=[q.NextRow()] [shape(q.GetColumn(1))]"
	catch(var/exception/e)
		out += " exec caught:[e.name]"
	q.Add("CREATE TABLE t (v)")
	try
		out += " create=[q.Execute(db)] [q.Error()] [shape(q.ErrorMsg())]"
	catch(var/exception/e2)
		out += " create caught:[e2.name]"
	del q
	del db
	fdel("tmp/p30dir/")
	return out

// Non-ASCII text through Add and GetColumn.
/proc/t31()
	var/database/db = fresh("tmp/p31.db")
	var/s = "caf[ascii2text(233)] [ascii2text(8364)]"
	var/database/query/q = new("SELECT ?, length(?), hex(?)", s, s, s)
	q.Execute(db)
	q.NextRow()
	var/v = q.GetColumn(1)
	var/out = "len=[length(s)] v=[codes(v)] sqllen=[q.GetColumn(2)] hex=[q.GetColumn(3)] same=[v == s]"
	q.Add("SELECT CAST(x'ff41' AS TEXT), CAST(x'c3' AS TEXT), hex(CAST(x'ff41' AS TEXT))")
	q.Execute(db)
	q.NextRow()
	out += " bad=[codes(q.GetColumn(1))] [codes(q.GetColumn(2))] [q.GetColumn(3)]"
	q.Add("SELECT '[s]', hex('[s]')")
	q.Execute(db)
	q.NextRow()
	out += " chunk=[codes(q.GetColumn(1))] [q.GetColumn(2)]"
	del q
	del db
	fdel("tmp/p31.db")
	return out

// ascii2text(0) is "" on dd.exe, so DM text holds no NUL to reach SQLite.
/proc/t32()
	var/database/db = fresh("tmp/p32.db")
	var/nul = ascii2text(0)
	var/s = "a[nul]b"
	var/out = "nul=[length(nul)] s=[length(s)]"
	var/database/query/q = new("SELECT ?, length(?), hex(?)", s, s, s)
	out += " exec=[q.Execute(db)] [q.Error()] [shape(q.ErrorMsg())] next=[q.NextRow()] [codes(q.GetColumn(1))] [shape(q.GetColumn(2))] [shape(q.GetColumn(3))]"
	q.Add("SELECT 'x[nul]y', 2")
	out += " chunk=[q.Execute(db)] [q.Error()] [shape(q.ErrorMsg())] next=[q.NextRow()] [codes(q.GetColumn(1))] [shape(q.GetColumn(2))]"
	del q
	del db
	fdel("tmp/p32.db")
	return out

// Text macros (\improper, \proper, \red) in arguments and in the query text go into
// SQLite as BYOND's raw marker bytes and come back unchanged.
/proc/t33()
	var/database/db = fresh("tmp/p33.db")
	var/s = "\improper Foo"
	var/p = "\proper bar"
	var/database/query/q = new("SELECT ?, hex(?), hex(?)", s, s, p)
	q.Execute(db)
	q.NextRow()
	var/v = q.GetColumn(1)
	var/out = "same=[v == s] len=[length(v) == length(s)] hex=[q.GetColumn(2)] [q.GetColumn(3)] e=[q.Error()]"
	q.Add("SELECT hex('[s]'), hex(?)", v)
	q.Execute(db)
	q.NextRow()
	out += " chunk=[q.GetColumn(1)] back=[q.GetColumn(2)] e=[q.Error()]"
	q.Add("SELECT hex('\red x')")
	q.Execute(db)
	q.NextRow()
	out += " red=[q.GetColumn(1)] e=[q.Error()]"
	del q
	del db
	fdel("tmp/p33.db")
	return out

// Text from SQLite that is not valid UTF-8: dd.exe then reads every byte outside a
// text-macro marker through the ANSI code page. Each entry is the blob, the length and
// characters of the text GetColumn returns, and the hex of that text written back.
/proc/t34()
	return blob_texts(list("ff41", "c3a9ff41", "80", "c3a980", "9f", "e282", "c0af", "ff2f", "ff2e", "ff30", "ff7f", "ff80", "41ff41", "e0a080", "e080", "f0908080", "f8", "c2", "c280", "dfbf", "e08080", "f0808080", "c1bf", "81", "8d", "90", "410042"), TRUE)

// Text-macro markers (0xFF and a code byte from 0x01 to 0x2D) in text from SQLite stay
// raw. Only the round trip is compared: rustyond holds the marker byte as U+FFFD, so
// length() and text2ascii() of such text differ (a text built-in gap). Raw bytes rustyond
// cannot hold at all (a lone 0xFF, 0xFF 0xFF, UTF-8 surrogates, code points past
// U+10FFFF) are left out; rustyond reports those with a diagnostic.
/proc/t35()
	return blob_texts(list("ff01", "ff0f", "ff10", "ff16", "ff1f", "ff20", "ff2d", "ff16c3a9", "ff16ff41", "c3a9ff16ff41", "ff41ff16c3a9", "ff2041ff41", "80ff1641", "c3a9ff2041"), FALSE)

/proc/blob_texts(list/blobs, chars)
	var/database/db = fresh("tmp/p34.db")
	var/out = ""
	for(var/b in blobs)
		var/database/query/q = new("SELECT CAST(x'[b]' AS TEXT)")
		q.Execute(db)
		q.NextRow()
		var/v = q.GetColumn(1)
		var/database/query/h = new("SELECT hex(?)", v)
		h.Execute(db)
		h.NextRow()
		out += chars ? "[b]:[length(v)]:[codes(v)]:[h.GetColumn(1)] " : "[b]:[h.GetColumn(1)] "
		del h
		del q
	del db
	fdel("tmp/p34.db")
	return out
