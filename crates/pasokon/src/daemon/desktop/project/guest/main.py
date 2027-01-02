def cleanup(request):
    stage = stage_dir(request.get("stage"))
    st = lstat(stage)
    if st is not None:
        try:
            if stat.S_ISDIR(st.st_mode):
                remove_tree(stage)
            else:
                os.unlink(stage)
        except OSError as error:
            fail(error_code(error))
    ok({})


def main():
    try:
        request = json.loads(sys.stdin.read())
        if not isinstance(request, dict):
            fail("backend")
        op = request.get("op")
        if op == "begin":
            begin(request)
        if op == "compare":
            compare(request)
        if op == "unpack":
            unpack(request)
        if op == "commit":
            commit(request)
        if op == "holds":
            holds(request)
        if op == "cleanup":
            cleanup(request)
        fail("backend")
    except Damaged:
        fail("damaged")
    except OSError as error:
        fail(error_code(error))
    except SystemExit:
        raise
    except Exception:
        fail("backend")


main()
