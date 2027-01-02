def possible_owner():
    return "%d:%d" % (os.getuid(), os.getgid())


def begin(request):
    source = request.get("source")
    stage = stage_dir(request.get("stage"))
    if not isinstance(source, str):
        fail("backend")
    replace = request.get("replace", True)
    if type(replace) is not bool:
        fail("backend")
    root_st = lstat(ROOT)
    if root_st is not None:
        if not stat.S_ISDIR(root_st.st_mode):
            fail("no_folder")
    else:
        try:
            os.mkdir(ROOT, 0o755)
        except PermissionError:
            try:
                subprocess.run(["sudo", "-n", "mkdir", "--", ROOT], check=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                subprocess.run(["sudo", "-n", "chown", "--", possible_owner(), ROOT],
                               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            except Exception as error:
                if error_code(error) == "disk_full":
                    fail("disk_full")
                fail("no_folder")
        except OSError as error:
            fail("disk_full" if error_code(error) == "disk_full" else "no_folder")
        root_st = lstat(ROOT)
        if root_st is None or not stat.S_ISDIR(root_st.st_mode):
            fail("no_folder")
    pasokon_st = lstat(PASOKON)
    if pasokon_st is not None and not stat.S_ISDIR(pasokon_st.st_mode):
        fail("not_ours")
    synced = load_synced() if pasokon_st is not None else None
    if other_project(synced, source, replace):
        fail("other_project")
    try:
        names = [name for name in os.listdir(ROOT) if name != ".pasokon"]
    except OSError as error:
        fail(error_code(error))
    if names and synced is None:
        fail("not_ours")
    if pasokon_st is None:
        try:
            os.mkdir(PASOKON, 0o700)
            os.chmod(PASOKON, 0o700)
        except OSError as error:
            fail(error_code(error))
    now = time.time()
    try:
        old_stages = os.listdir(PASOKON)
    except OSError as error:
        fail(error_code(error))
    for name in old_stages:
        if not name.startswith("stage-"):
            continue
        path = os.path.join(PASOKON, name)
        st = lstat(path)
        if st is None or not stat.S_ISDIR(st.st_mode):
            continue
        if now - st.st_mtime > 3600:
            try:
                remove_tree(path)
            except OSError:
                pass
    if lstat(stage) is not None:
        try:
            remove_tree(stage)
        except OSError as error:
            fail(error_code(error))
    try:
        os.mkdir(stage, 0o700)
        os.chmod(stage, 0o700)
        parts = os.path.join(stage, "parts")
        os.mkdir(parts, 0o700)
        os.chmod(parts, 0o700)
    except OSError as error:
        fail(error_code(error))
    ok({})


def compare(request):
    stage = stage_dir(request.get("stage"))
    data = load_list(stage)
    files = data["files"]
    synced = load_synced()
    if synced is None or synced["source"] != data["source"]:
        ok({"need": list(range(len(files)))})
    need = []
    for index, item in enumerate(files):
        parts = path_parts(item["path"])
        found = inside_path(parts)
        if found is None or not stat.S_ISREG(found[1].st_mode):
            need.append(index)
            continue
        path, st = found
        if st.st_size != item["size"]:
            need.append(index)
            continue
        if bool(st.st_mode & stat.S_IXUSR) != item["exec"]:
            need.append(index)
            continue
        try:
            digest = sha_text(path)
        except OSError:
            digest = None
        if digest != item["sha256"]:
            need.append(index)
    ok({"need": need})



def holds(request):
    source = request.get("source")
    if not isinstance(source, str):
        fail("backend")
    root_st = lstat(ROOT)
    if root_st is None or not stat.S_ISDIR(root_st.st_mode):
        ok({"holds": "nothing"})
    pasokon_st = lstat(PASOKON)
    if pasokon_st is None or not stat.S_ISDIR(pasokon_st.st_mode):
        ok({"holds": "nothing"})
    data = load_synced()
    if data is None or data["state"] != "done" or data["source"] == "":
        ok({"holds": "nothing"})
    if data["source"] == source:
        ok({"holds": "ours"})
    ok({"holds": "other"})
